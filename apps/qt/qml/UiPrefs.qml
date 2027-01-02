pragma Singleton
import QtQuick
import Kopuz

QtObject {
    id: prefs
    readonly property var builtin: ({
        customStyle: "", accentColor: "", cornerRadius: -1, spacingUnit: 0, heroImage: "", dialRows: 2,
        controlsUpTop: false, playerZoom: 1, navPosition: "", scrollSensitivity: 100,
        themeSource: "style", appearance: "style", automaticFrame: true,
        motion: "full", snow: true, accent: "auto", ambient: "off", scale: 100, pageWidth: "full", font: "",
        start: "home", tipsClosed: false, railExpanded: false, panel: true, panelWidth: 260, panelOrder: [], panelSide: "left",
        panelAlwaysVisible: false, pins: true, playlists: true, playlistCovers: false,
        playerSize: "normal", playerCover: "medium", shuffle: true, repeat: true, volume: true, wheelVolumeOff: false,
        queue: true, lyrics: true, favorite: true, quality: false, miniFrameless: false, miniHidesMain: true,
        trayLyrics: false, sheetTab: "lyrics", sheetPlugin: "", sheetFolded: false, dockTab: "queue", dockPlugin: "", sheetSide: "right", queueSide: "right", queueStyle: "classic",
        lyricsSize: 100, backdrop: "solid", heroSize: "auto",
        visualizer: "off", visualizerPlace: "now_playing", visualizerIntensity: 65,
        libraryView: {}, facets: {}, density: "system", view: "grid", tileSize: "medium", similarArtists: true,
        shortcuts: {}, queueWidth: 360, lyricsWidth: 416, history: true, recentActions: [], recents: 5, currentTrackFirst: false, errors: true, trackToast: "off",
        hyprRounding: false, hyprAccent: false, hyprLyrics: false, hyprLyricsEdge: "bottom", hyprShortcuts: true, hyprExport: false,
        navOrder: [], hiddenNav: ["playlists", "downloads", "stats"], homeOrder: [], hiddenHome: [],
        feedOrder: [], hiddenFeed: ["jump", "added", "genre", "artists", "recent"],
        homeHeroHeight: 260, quickDialRandom: false, listenLayout: "cards", mutedJobs: []
    })
    // Keep saved values separate so dropping a file immediately reveals the user's choices.
    readonly property var config: Daemon.customization ? JSON.parse(Daemon.customization) : ({})
    readonly property var styleOverrides: config.styleOverrides || ({})
    readonly property var customStyles: config.styles || ({})
    readonly property var customStyleList: Object.values(customStyles)
    readonly property string configuredStyle: config.values?.customStyle ?? saved.customStyle ?? config.defaults?.customStyle ?? ""
    readonly property string forcedStyle: Theme.forced && customStyles[Theme.forced] ? Theme.forced : ""
    readonly property string builtinStyleKey: {
        if (Theme.forced === "material" || (!Theme.forced && Store.config.uiStyle === "UI_STYLE_MATERIAL3"))
            return "material"
        if (Theme.forced === "vaxry" || (!Theme.forced && Store.config.uiStyle === "UI_STYLE_VAXRY"))
            return "vaxry"
        return "kopuz"
    }
    readonly property string activeStyleId: {
        if (Theme.forced)
            return forcedStyle
        if (Store.lockFor("uiStyle"))
            return ""
        return configuredStyle && customStyles[configuredStyle] ? configuredStyle : ""
    }
    readonly property var activeStyle: activeStyleId ? customStyles[activeStyleId] || null : null
    readonly property var activeLayer: activeStyle || styleOverrides[builtinStyleKey] || null
    readonly property var defaults: Object.assign({}, builtin, config.defaults, activeLayer?.defaults)
    property var saved: ({})
    readonly property var values: Object.assign({}, defaults, saved, activeLayer?.values, config.values)
    function locked(key) { return !!(config.locks?.[key] || activeLayer?.locks?.[key]) }
    function lockFor(key) {
        const path = config.locks?.[key] || activeLayer?.locks?.[key]
        return path ? Api.t("setting_locked_by_file", { path }) : ""
    }
    function copyToml() {
        const current = Object.assign({}, values, { navPosition: Nav.preferredPosition })
        const base = Object.assign({}, builtin, { navPosition: Theme.material ? "left" : "top" })
        Nav.copy(Daemon.interfaceToml(JSON.stringify(current), JSON.stringify(base)), Api.t("qt_copied"))
    }
    readonly property bool panelEnabled: values.pins || values.playlists
    readonly property bool panelOpen: values.panelAlwaysVisible || values.panel
    readonly property bool catalog: !!Store.capabilities.discover || (Store.capabilities.pages || []).length > 0
    readonly property string homeOrderKey: catalog ? "feedOrder" : "homeOrder"
    readonly property string homeHiddenKey: catalog ? "hiddenFeed" : "hiddenHome"
    readonly property var hidden: values[homeHiddenKey]
    readonly property var home: {
        const labels = {
            mix: Api.t("for_you"), hero: Api.t("home_section_hero"), jump: Api.t("jump_back_in"),
            listen: Api.t("listen_now"), added: Api.t("recently_added"), releases: Api.t("new_releases"),
            genre: Api.t("made_for_you"), artists: Api.t("top_artists"), lists: Api.t("home_section_playlists"),
            recent: Api.t("recently_played"), catalog: Api.t("home_section_catalog"), dial: Api.t("qt_dial")
        }
        const ids = catalog ? ["hero", "dial", "mix", "catalog", "lists", "jump", "added", "genre", "artists", "recent"]
            : ["hero", "dial", "mix", "jump", "listen", "added", "releases", "genre", "artists", "lists", "recent"]
        return ordered(ids.map(id => ({ id, label: labels[id] })), values[homeOrderKey])
    }
    function heroHeight(value) { return Math.min(800, Math.max(220, Math.round(value))) }
    function resetHome() {
        const order = homeOrderKey
        const hidden = homeHiddenKey
        Nav.prompt({
            title: Api.t("customize_home"), text: Api.t("reset_home_confirm"), icon: "refresh", confirm: Api.t("reset_home"),
            done: () => prefs.save({
                [order]: prefs.defaults[order],
                [hidden]: prefs.defaults[hidden],
                homeHeroHeight: prefs.defaults.homeHeroHeight,
                heroImage: prefs.defaults.heroImage,
                dialRows: prefs.defaults.dialRows,
                quickDialRandom: prefs.defaults.quickDialRandom,
                listenLayout: prefs.defaults.listenLayout
            })
        })
    }

    readonly property var jobKinds: [
        { id: "JOB_KIND_SCAN", label: Api.t("job_scan") },
        { id: "JOB_KIND_LIBRARY_SYNC", label: Api.t("job_library_sync") },
        { id: "JOB_KIND_FAVORITES_SYNC", label: Api.t("job_favorites_sync") },
        { id: "JOB_KIND_PLAYLIST_SYNC", label: Api.t("job_playlist_sync") },
        { id: "JOB_KIND_DOWNLOAD", label: Api.t("job_download") },
        { id: "JOB_KIND_URL_DOWNLOAD", label: Api.t("job_url_download") },
        { id: "JOB_KIND_AUDIO_RIP", label: Api.t("job_audio_rip") }
    ]
    readonly property bool compact: values.density === "compact" || (values.density === "system" && Desktop.compact)
    readonly property bool table: values.view === "table"
    readonly property int tileWidth: values.tileSize === "small" ? 156 : values.tileSize === "large" ? 256 : 196
    readonly property real barScale: values.playerSize === "small" ? 0.85 : values.playerSize === "large" ? 1.2 : 1
    readonly property int barHeight: Math.ceil(Math.max(Theme.playerHeight, Theme.font.normal * (Theme.sectioned ? (values.quality ? 4.5 : 3) : 5) + Theme.spacing.small) * barScale)
    readonly property int coverSize: Math.round((Theme.sectioned ? Theme.trackHeight : values.playerCover === "small" ? 40 : values.playerCover === "large" ? 72 : 56) * barScale)
    function stackedPlayer(width) {
        return width < (Theme.sectioned ? 980 * barScale : 820)
    }
    function playerHeight(width) {
        return barHeight + (stackedPlayer(width) ? Math.ceil(Theme.spacing.large * 2.5 * barScale) : 0)
    }
    readonly property var scaleSteps: [80, 90, 100, 110, 125, 140]
    function stepScale(delta) {
        if (locked("scale"))
            return
        const current = values.scale
        const target = delta > 0
            ? scaleSteps.find(step => step > current) ?? scaleSteps[scaleSteps.length - 1]
            : scaleSteps.slice().reverse().find(step => step < current) ?? scaleSteps[0]
        if (target !== current)
            set("scale", target)
    }
    readonly property int pageLimit: values.pageWidth === "standard" ? 1400 : values.pageWidth === "wide" ? 1920 : 100000
    readonly property string quality: {
        const track = Store.track
        return track ? [track.format, track.bitDepth ? Api.t("bit_depth_bits", { bits: track.bitDepth }) : "",
            track.khz ? Api.t("sample_rate_khz", { khz: track.khz / 1000 }) : "",
            track.bitrate ? Api.t("bitrate_kbps", { kbps: track.bitrate }) : ""].filter(part => !!part).join(" · ") : ""
    }

    property int shortcutRevision: 0
    function refreshShortcuts() {
        const revision = ++shortcutRevision
        Api.call("GetFrontendPrefs", { frontend: "qt" }, reply => {
            if (revision !== prefs.shortcutRevision) return
            const entry = (reply.prefs || []).find(item => item.key === "ui.shortcuts")
            let shortcuts
            try {
                shortcuts = entry ? JSON.parse(entry.value) : {}
            } catch (ignored) { return }
            if (!shortcuts || typeof shortcuts !== "object" || Array.isArray(shortcuts)) return
            if (JSON.stringify(prefs.saved.shortcuts) === JSON.stringify(entry ? shortcuts : undefined)) return
            const next = Object.assign({}, prefs.saved)
            if (entry) next.shortcuts = shortcuts
            else delete next.shortcuts
            prefs.saved = next
        })
    }

    function load(entries) {
        ++shortcutRevision
        const next = {}
        const pane = entries.find(entry => entry.key === "pane_width")
        if (pane && Number(pane.value) >= 280)
            next.queueWidth = next.lyricsWidth = Number(pane.value)
        for (const entry of entries) {
            if (entry.key === "materialTopBar")
                next.controlsUpTop = entry.value === "true"
            if (entry.key === "nowPlayingScale" && Number(entry.value) > 0)
                next.playerZoom = Number(entry.value)
            if (entry.key === "shortcuts" || entry.key === "home_hidden") {
                try {
                    const old = JSON.parse(entry.value)
                    if (entry.key === "home_hidden" && Array.isArray(old) && next.hiddenHome === undefined) {
                        const ids = { continue: "hero", listen: "jump", recents: "recent" }
                        next.hiddenHome = defaults.hiddenHome.concat(old.map(id => ids[id] || id))
                    } else if (entry.key === "shortcuts" && next.shortcuts === undefined) {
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
        if ("homeHeroHeight" in next) next.homeHeroHeight = heroHeight(next.homeHeroHeight)
        if ("scale" in next) next.scale = Math.max(80, Math.min(140, next.scale))
        if ("scrollSensitivity" in next) next.scrollSensitivity = Math.max(20, Math.min(300, next.scrollSensitivity))
        if ("panelWidth" in next) next.panelWidth = panelSize(next.panelWidth, next.panelWidth)
        for (const key of ["queueWidth", "lyricsWidth"])
            if (key in next) next[key] = Math.max(280, Math.min(600, next[key]))
        saved = next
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

    function clearFacetKey(key) {
        const current = values.facets || {}
        let changed = false
        const updated = {}
        for (const facet of Object.keys(current)) {
            const entry = Object.assign({}, current[facet])
            if (key in entry) {
                delete entry[key]
                changed = true
            }
            if (Object.keys(entry).length) updated[facet] = entry
        }
        if (changed) set("facets", updated)
    }

    function set(key, value) {
        if (locked(key) || values[key] === value)
            return
        const changes = {}
        changes[key] = value
        if (key === "history" && !value)
            changes.recentActions = []
        if (key === "recents")
            changes.recentActions = values.recentActions.slice(0, value)
        save(changes)
    }

    property var pendingWrites: new Map()
    function write(entries) {
        for (const entry of entries)
            pendingWrites.set(entry.key, entry)
        const current = () => entries.filter(entry => prefs.pendingWrites.get(entry.key) === entry)
        Api.call("SetFrontendPrefs", { frontend: "qt", entries }, () => {
            for (const entry of current())
                prefs.pendingWrites.delete(entry.key)
        }, error => {
            if (!current().length) return
            Store.retryError(error, () => {
                // A late Retry must never undo a newer change to the same preference.
                const remaining = current()
                if (remaining.length) prefs.write(remaining)
            })
        })
    }

    function save(changes) {
        const keys = Object.keys(changes).filter(key => !locked(key))
        if (!keys.length) return
        if (keys.includes("shortcuts")) ++shortcutRevision
        const next = Object.assign({}, saved)
        const legacy = { controlsUpTop: "materialTopBar", playerZoom: "nowPlayingScale" }
        const entries = keys.map(key => {
            next[key] = changes[key]
            return { key: legacy[key] || "ui." + key, value: JSON.stringify(changes[key]) }
        })
        saved = next
        write(entries)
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
