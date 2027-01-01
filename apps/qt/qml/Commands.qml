pragma Singleton
import QtQuick
import Kopuz

QtObject {
    readonly property var fixedKeys: defaults.filter(command => command.fixed).reduce((keys, command) => keys.concat(command.keys), [])
    // Reading values here would rebuild every Shortcut on each saved preference.
    readonly property var shortcuts: UiPrefs.values.shortcuts
    readonly property var list: defaults.map(command => {
        const keys = shortcuts[command.id]
        return Array.isArray(keys) && !command.fixed
            ? Object.assign({}, command, { keys: keys.filter(key => !fixedKeys.includes(key)) }) : command
    })
    readonly property var defaults: [
        { id: "player.toggle", fixed: true, group: Api.t("playback_extras"), label: Api.t("mac_play_or_pause"), icon: "play", keys: ["Space"], typing: false, when: () => !!Store.track, run: () => Store.toggle() },
        { id: "player.next", group: Api.t("playback_extras"), label: Api.t("mac_next_song"), icon: "next", keys: ["Ctrl+Right", "Media Next"], run: () => Store.next() },
        { id: "player.previous", group: Api.t("playback_extras"), label: Api.t("mac_previous_song"), icon: "previous", keys: ["Ctrl+Left", "Media Previous"], run: () => Store.previous() },
        { id: "player.seek_forward", group: Api.t("playback_extras"), label: Api.t("seek_forward"), icon: "chevron_right", keys: ["Right"], typing: false, when: () => Store.canSeek, run: () => Store.seek(Store.positionMs() + 5000) },
        { id: "player.seek_backward", group: Api.t("playback_extras"), label: Api.t("seek_backward"), icon: "back", keys: ["Left"], typing: false, when: () => Store.canSeek, run: () => Store.seek(Store.positionMs() - 5000) },
        { id: "player.volume_up", group: Api.t("playback_extras"), label: Api.t("volume_up"), icon: "volume", keys: ["Ctrl+Up"], typing: false, run: () => Store.setVolume(Store.volume + 0.05) },
        { id: "player.volume_down", group: Api.t("playback_extras"), label: Api.t("volume_down"), icon: "volume_low", keys: ["Ctrl+Down"], typing: false, run: () => Store.setVolume(Store.volume - 0.05) },
        { id: "player.mute", group: Api.t("playback_extras"), label: Api.t("toggle_mute"), icon: "volume_off", keys: ["M"], typing: false, run: () => Store.toggleMute() },
        { id: "player.shuffle", group: Api.t("playback_extras"), label: Api.t("shuffle"), icon: "shuffle", keys: ["Ctrl+S"], typing: false, run: () => Store.toggleShuffle() },
        { id: "player.repeat", group: Api.t("playback_extras"), label: Api.t("mac_repeat"), icon: "repeat", keys: ["Ctrl+R"], typing: false, run: () => Store.cycleLoop() },
        { id: "player.stop", group: Api.t("playback_extras"), label: Api.t("stop"), icon: "pause", keys: ["Media Stop"], when: () => !!Store.track, run: () => Api.call("Stop", {}) },
        { id: "player.favorite", group: Api.t("playback_extras"), label: Api.t("mac_add_current_song_to_favorites"), dynamicLabel: () => Api.t(Store.track && Store.isFavorite(Store.track.key) ? "mac_remove_current_song_from_favorites" : "mac_add_current_song_to_favorites"), icon: "favorite", keys: ["Ctrl+D"], typing: false, when: () => !!Store.track, run: () => Store.setFavorite(Store.track.key, !Store.isFavorite(Store.track.key)) },
        { id: "player.speed", group: Api.t("playback_extras"), label: Api.t("playback_speed"), icon: "timer", keys: [], when: () => !!Store.track, palette: true, run: () => Nav.submenu(Nav.speedMenu()) },
        { id: "player.sleep", group: Api.t("playback_extras"), label: Api.t("sleep_timer"), icon: "timer", keys: [], palette: true, run: () => Nav.submenu(Nav.sleepMenu()) },
        { id: "player.radio", group: Api.t("playback_extras"), label: Api.t("mac_start_station_from_current_song"), icon: "radio", keys: [], when: () => !!Store.track && !!Store.capabilities.trackRadio, run: () => Store.play({ trackRadio: { key: Store.track.key } }) },
        { id: "queue.shuffle", group: Api.t("shortcuts_queue"), label: Api.t("mac_shuffle_up_next"), icon: "shuffle", keys: [], when: () => Store.queueLength > 1, run: () => Store.shuffleUpcoming() },
        { id: "queue.mix", group: Api.t("shortcuts_queue"), label: Api.t("mix_from_queue"), icon: "radio", keys: [], when: () => Store.queueLength > 0 && !!Store.capabilities.mixRadio, run: () => Store.mixQueue() },
        { id: "queue.clear", group: Api.t("shortcuts_queue"), label: Api.t("mac_clear_up_next"), icon: "clear_all", keys: [], when: () => Store.queueLength > 1, run: () => Store.clearUpcoming() },

        { id: "view.dock", group: Api.t("view"), label: Api.t("show_side_panel"), icon: "queue", keys: [], when: () => !Nav.pane && !Nav.nowPlaying, run: () => Nav.openDock() },
        { id: "view.queue", group: Api.t("view"), label: Api.t("mac_show_up_next"), icon: "queue", keys: ["Q"], typing: false, run: () => Nav.togglePane("queue") },
        { id: "view.lyrics", group: Api.t("view"), label: Api.t("mac_show_lyrics"), icon: "lyrics", keys: ["L"], typing: false, run: () => Nav.togglePane("lyrics") },
        { id: "view.fullscreen", group: Api.t("view"), label: Api.t("now_playing"), icon: "open_full", keys: ["F", "Ctrl+Shift+F"], typing: false, run: () => Nav.nowPlaying = !Nav.nowPlaying },
        { id: "view.visualizer", group: Api.t("view"), label: Api.t("visualizer"), icon: "graphic_eq", keys: [], palette: true, run: () => Nav.submenu(Nav.visualizerMenu()) },
        { id: "view.player_on_other_display", group: Api.t("view"), label: Api.t("player_on_other_display"), icon: "open_full", keys: [], when: () => Application.screens.length > 1, run: () => Nav.stageRequested() },
        { id: "panel.reset_order", group: Api.t("view"), label: Api.t("panel_reset_order"), icon: "history", keys: [], when: () => UiPrefs.values.panelOrder.length > 0, run: () => Store.resetPanelOrder() },
        { id: "view.mini_player", group: Api.t("view"), label: Api.t("mini_player"), icon: "unfold", keys: Qt.platform.os === "osx" ? ["Ctrl+Shift+M", "Meta+M"] : ["Ctrl+M"], run: () => Nav.mini = !Nav.mini },
        { id: "view.zoom_in", group: Api.t("view"), label: Api.t("zoom_in"), icon: "add", keys: ["Ctrl+=", "Ctrl++"], when: () => Nav.nowPlaying ? !UiPrefs.locked("playerZoom") : !UiPrefs.locked("scale"), run: () => Nav.nowPlaying ? Store.setNowPlayingScale(Store.nowPlayingScale + 0.1) : UiPrefs.stepScale(1) },
        { id: "view.zoom_out", group: Api.t("view"), label: Api.t("zoom_out"), icon: "remove", keys: ["Ctrl+-"], when: () => Nav.nowPlaying ? !UiPrefs.locked("playerZoom") : !UiPrefs.locked("scale"), run: () => Nav.nowPlaying ? Store.setNowPlayingScale(Store.nowPlayingScale - 0.1) : UiPrefs.stepScale(-1) },
        { id: "view.zoom_reset", group: Api.t("view"), label: Api.t("zoom_reset"), icon: "refresh", keys: ["Ctrl+0"], when: () => Nav.nowPlaying ? !UiPrefs.locked("playerZoom") : !UiPrefs.locked("scale"), run: () => Nav.nowPlaying ? Store.setNowPlayingScale(1) : UiPrefs.set("scale", 100) },
        { id: "view.window_fullscreen", group: Api.t("view"), label: Api.t("menu_toggle_full_screen"), icon: "open_full", keys: Qt.platform.os === "osx" ? ["Ctrl+Meta+F", "F11"] : ["F11"], run: () => Nav.fullScreenRequested() },

        { id: "app.palette", fixed: true, group: Api.t("interface_nav"), label: Api.t("command_palette"), icon: "search", keys: ["Ctrl+K", "Ctrl+P"], run: () => Nav.paletteRequested("") },
        { id: "nav.search", group: Api.t("interface_nav"), label: Api.t("search"), icon: "search", keys: ["Ctrl+F", "/"], typing: false, run: () => Nav.section === "library" && Nav.depth === 1 && !Nav.nowPlaying ? Nav.focusLibraryFilter() : Nav.paletteRequested("") },
        { id: "nav.back", fixed: true, group: Api.t("interface_nav"), label: Api.t("go_back"), icon: "back", keys: ["Alt+Left", "Back"], when: () => Nav.canGoBack || Nav.nowPlaying, run: () => Nav.nowPlaying ? Nav.nowPlaying = false : Nav.back() },
        { id: "nav.forward", fixed: true, group: Api.t("interface_nav"), label: Api.t("go_forward"), icon: "chevron_right", keys: ["Alt+Right", "Forward"], when: () => Nav.canGoForward, run: () => Nav.forward() },
        { id: "nav.home", group: Api.t("interface_nav"), label: Api.t("home"), icon: "home", keys: ["Ctrl+1"], run: () => Nav.go("home") },
        { id: "nav.library", group: Api.t("interface_nav"), label: Api.t("library"), icon: "library", keys: ["Ctrl+2"], run: () => Nav.go("library") },
        { id: "nav.discover", group: Api.t("interface_nav"), label: Api.t("discover"), icon: "explore", keys: ["Ctrl+3"], when: () => Store.canDiscover, run: () => Nav.go("discover") },
        { id: "nav.radio", group: Api.t("interface_nav"), label: Api.t("radio"), icon: "radio", keys: ["Ctrl+4"], run: () => Nav.go("radio") },
        { id: "nav.stats", group: Api.t("interface_nav"), label: Api.t("listening_show_stats"), icon: "stats", keys: ["Ctrl+5"], run: () => Nav.go("stats") },
        { id: "nav.downloads", group: Api.t("interface_nav"), label: Api.t("downloads"), icon: "download", keys: ["Ctrl+6"], run: () => Nav.go("downloads") },
        { id: "app.settings", group: Api.t("interface_nav"), label: Api.t("settings"), icon: "settings", keys: ["Ctrl+,"], run: () => Nav.go("settings") },
        { id: "app.notifications", group: Api.t("interface_nav"), label: Api.t("notifications"), icon: "notifications", keys: [], run: () => Nav.submenu(Nav.noticesMenu()) },
        { id: "app.shortcuts", group: Api.t("interface_nav"), label: Api.t("keyboard_shortcuts"), icon: "key", keys: ["?", "F1"], typing: false, run: () => Nav.shortcutsRequested() },

        { id: "library.scan", group: Api.t("library"), label: Api.t("rescan_library"), icon: "refresh", keys: ["Ctrl+Shift+R"], when: () => !!Store.capabilities.scanFolders, run: () => Store.startJob("JOB_KIND_SCAN") },
        { id: "library.sync", group: Api.t("library"), label: Api.t("mac_sync_with_the_server"), icon: "sync", keys: [], when: () => !!Store.capabilities.sync, run: () => Store.startJob("JOB_KIND_LIBRARY_SYNC") },
        { id: "playlist.new", group: Api.t("library"), label: Api.t("mac_new_playlist") + "…", icon: "playlist_add", keys: ["Ctrl+N"], when: () => Store.canEditPlaylists, run: () => Nav.newPlaylist([]) },
        { id: "playlist.new_folder", group: Api.t("library"), label: Api.t("new_folder") + "…", icon: "folder", keys: [], when: () => !!Store.capabilities.folders, run: () => Nav.newPlaylistFolder() },
        { id: "playlist.import", group: Api.t("library"), label: Api.t("mac_import_playlist") + "…", icon: "open_new", keys: [], when: () => Store.canEditPlaylists, run: () => Nav.importPlaylist() },
        { id: "library.upload", group: Api.t("library"), label: Api.t("upload_music"), icon: "open_new", keys: [], when: () => !!Store.capabilities.uploads, run: () => Nav.uploadRequested(Store.activeSource) },
        { id: "go.open_link", group: Api.t("interface_nav"), label: Api.t("qt_open_link") + "…", icon: "link", keys: [], run: () => Nav.prompt({ title: Api.t("qt_open_link"), icon: "link", placeholder: "kopuz://", confirm: Api.t("palette_hint_open"), input: true, done: text => { if (text.trim()) Api.call("OpenListenLink", { link: text.trim() }) } }) },
        { id: "downloads.add_url", group: Api.t("library"), label: Api.t("downloader_add_url"), icon: "download", keys: [], run: () => Nav.downloadUrl() },
        { id: "network.offline", group: Api.t("library"), label: Api.t("offline_mode"), icon: "wifi_off", keys: [], run: () => Store.toggleOffline() },
        { id: "source.switch", group: Api.t("library"), label: Api.t("qt_switch_source") + "…", icon: "cloud", keys: [], palette: false, when: () => switchable.length > 0, run: () => Nav.submenu(switchable.map(source => ({ label: source.name || source.id, icon: "cloud", service: source.service?.icon, checked: !!source.active, action: () => Store.selectSource(source.id) }))) },
        { id: "app.setup", group: Api.t("library"), label: Api.t("add_source"), icon: "build", keys: [], when: () => Nav.setupDecided, run: () => Nav.setupRequested() }
    ]

    readonly property var switchable: Store.sources.filter(source =>
        !source.active && source.id !== Store.activeSource?.id && (!Store.network.internetDown || source.worksOffline))

    function groupIndex(command) {
        const area = command.id.split(".")[0]
        if (area === "player") return 0
        if (area === "queue") return 1
        if (["library", "playlist", "downloads", "network"].includes(area)) return 2
        if (["nav", "go"].includes(area)) return 3
        if (["view", "panel"].includes(area)) return 4
        return 5
    }

    function bindShortcut(id, sequence) {
        if (get(id)?.fixed || fixedKeys.includes(sequence)) return
        const next = Object.assign({}, UiPrefs.values.shortcuts)
        for (const command of list) {
            if (command.keys.includes(sequence))
                next[command.id] = command.keys.filter(key => key !== sequence)
        }
        const original = defaults.find(command => command.id === id)
        next[id] = (sequence ? [sequence] : []).concat(original.keys.filter(key => key.startsWith("Media") && key !== sequence && !owner(key, id)))
        UiPrefs.set("shortcuts", next)
    }

    function owner(sequence, except) {
        return list.find(command => command.id !== except && command.keys.includes(sequence)) || null
    }

    function reset(id) {
        const next = id ? Object.assign({}, UiPrefs.values.shortcuts) : {}
        if (id) {
            const restored = defaults.find(command => command.id === id).keys
            for (const command of list) {
                if (command.id !== id && command.keys.some(key => restored.includes(key)))
                    next[command.id] = command.keys.filter(key => !restored.includes(key))
            }
            delete next[id]
        }
        UiPrefs.set("shortcuts", next)
    }

    readonly property var keyNames: ({
        [Qt.Key_Left]: "Left", [Qt.Key_Right]: "Right", [Qt.Key_Up]: "Up", [Qt.Key_Down]: "Down",
        [Qt.Key_Space]: "Space", [Qt.Key_Return]: "Return", [Qt.Key_Enter]: "Enter", [Qt.Key_Tab]: "Tab",
        [Qt.Key_Backspace]: "Backspace", [Qt.Key_Delete]: "Delete", [Qt.Key_Insert]: "Insert",
        [Qt.Key_Home]: "Home", [Qt.Key_End]: "End", [Qt.Key_PageUp]: "PgUp", [Qt.Key_PageDown]: "PgDown",
        [Qt.Key_Comma]: ",", [Qt.Key_Period]: ".", [Qt.Key_Slash]: "/", [Qt.Key_Minus]: "-", [Qt.Key_Equal]: "=",
        [Qt.Key_Plus]: "+", [Qt.Key_Semicolon]: ";", [Qt.Key_BracketLeft]: "[", [Qt.Key_BracketRight]: "]",
        [Qt.Key_Question]: "?", [Qt.Key_Backslash]: "\\", [Qt.Key_Apostrophe]: "'", [Qt.Key_QuoteLeft]: "`",
        [Qt.Key_MediaPlay]: "Media Play", [Qt.Key_MediaNext]: "Media Next", [Qt.Key_MediaPrevious]: "Media Previous",
        [Qt.Key_MediaStop]: "Media Stop", [Qt.Key_MediaTogglePlayPause]: "Media Play"
    })

    function sequenceOf(event) {
        const modifierKeys = [Qt.Key_Control, Qt.Key_Shift, Qt.Key_Alt, Qt.Key_Meta, Qt.Key_AltGr]
        if (modifierKeys.indexOf(event.key) >= 0)
            return ""
        let name = keyNames[event.key]
        if (!name && event.key >= Qt.Key_F1 && event.key <= Qt.Key_F24)
            name = "F" + (event.key - Qt.Key_F1 + 1)
        if (!name && ((event.key >= Qt.Key_A && event.key <= Qt.Key_Z) || (event.key >= Qt.Key_0 && event.key <= Qt.Key_9)))
            name = String.fromCharCode(event.key)
        if (!name)
            return ""
        let prefix = ""
        if (event.modifiers & Qt.ControlModifier) prefix += "Ctrl+"
        if (event.modifiers & Qt.AltModifier) prefix += "Alt+"
        if (event.modifiers & Qt.MetaModifier) prefix += "Meta+"
        if ((event.modifiers & Qt.ShiftModifier) && name.length > 1 || (event.modifiers & Qt.ShiftModifier) && /[A-Z0-9]/.test(name)) prefix += "Shift+"
        return prefix + name
    }

    function applies(command) {
        return !command.when || command.when()
    }

    function get(id) {
        return list.find(command => command.id === id) || null
    }

    function run(id) {
        const command = get(id)
        if (command && applies(command))
            command.run()
    }

    function tip(id, label) {
        const key = get(id)?.keys.find(value => !value.startsWith("Media") && !["Back","Forward"].includes(value))
        return key ? label + "  " + keyLabel(key) : label
    }

    function keyLabel(sequence) {
        const symbols = { Left: "←", Right: "→", Up: "↑", Down: "↓" }
        const mac = Qt.platform.os === "osx"
        if (mac)
            Object.assign(symbols, { Tab: "⇥", Return: "↩", Enter: "⌤", Backspace: "⌫", Delete: "⌦", Escape: "⎋" })
        return sequence.split(", ").map(stroke => {
            const prefix = stroke.match(/^(?:(?:Ctrl|Alt|Shift|Meta)\+)*/)[0]
            const key = stroke.slice(prefix.length)
            const modifiers = mac ? [["Meta", "⌃"], ["Alt", "⌥"], ["Shift", "⇧"], ["Ctrl", "⌘"]]
                .filter(pair => prefix.includes(pair[0])).map(pair => pair[1]).join("") : prefix
            return modifiers + (symbols[key] || key)
        }).join(" ")
    }
}
