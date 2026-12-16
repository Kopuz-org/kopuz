import QtQuick
import QtQuick.Layouts
import Kopuz

SettingsPane {
    id: pane
    property var cache: null
    property string checking: ""

    readonly property var job: Object.values(Store.jobs)[0] || null
    readonly property var update: Store.update || ({})

    Component.onCompleted: loadCache()
    function loadCache() {
        Api.call("GetOfflineCacheStatus", {}, reply => pane.cache = reply, () => {})
    }
    Connections {
        target: Store
        function onConfigViewChanged() { pane.loadCache() }
    }

    component PathRow: SettingRow {
        id: pathRow
        required property string filter
        property string actionText: Api.t("choose")
        subtitle: Store.config[setting] || ""
        TextButton {
            visible: !!Store.config[pathRow.setting]
            kind: "text"
            text: Api.t("clear")
            onClicked: Store.setConfig(pathRow.setting, "")
        }
        TextButton {
            kind: "tonal"
            text: pathRow.actionText
            onClicked: {
                const key = pathRow.setting
                Nav.fileRequested({ title: pathRow.title, nameFilters: [pathRow.filter],
                    done: file => Store.setConfig(key, file) })
            }
        }
    }

    SettingsCard {
        title: Api.t("appearance")
        SettingChoice {
            title: Api.t("language")
            setting: "language"
            options: JSON.parse(Daemon.languages()).map(pair => ({ value: pair[0], label: pair[1] }))
        }
        SettingChoice {
            title: qsTr("Style")
            setting: "uiStyle"
            value: Store.config.uiStyle === "UI_STYLE_MATERIAL3" ? "UI_STYLE_MATERIAL3" : "UI_STYLE_NORMAL"
            options: [
                { value: "UI_STYLE_NORMAL", label: qsTr("Kopuz") },
                { value: "UI_STYLE_MATERIAL3", label: qsTr("Material 3 Expressive") }
            ]
        }
        SettingChoice {
            visible: !Theme.material
            title: Api.t("interface_nav")
            value: Nav.position
            options: [
                { value: "top", label: qsTr("Top bar") },
                { value: "left", label: Api.t("interface_sidebar") }
            ]
            onChosen: value => Nav.setPosition(value)
        }
        SettingChoice {
            title: Api.t("appearance")
            preference: "appearance"
            lockKey: "theme"
            options: [
                { value: "style", label: Api.t("default_theme") },
                { value: "system", label: Api.t("sample_rate_mode_system") },
                { value: "light", label: Api.t("theme_group_light") },
                { value: "dark", label: Api.t("theme_group_dark") }
            ]
        }
        SettingChoice {
            objectName: "themeSource"
            title: qsTr("Theme source")
            preference: "themeSource"
            lockKey: "theme"
            value: Theme.source
            options: [
                { value: "desktop", label: qsTr("Follow system") },
                { value: "palette", label: qsTr("Kopuz themes") },
                { value: "cover", label: qsTr("Album artwork") },
                { value: "gradient", label: Api.t("album_art_gradient") },
                { value: "live", label: Api.t("live_theme") }
            ]
            onChosen: choice => {
                if (choice === "cover" || choice === "desktop" || choice === "live")
                    UiPrefs.set("accent", "auto")
            }
            subtitle: Theme.system ? qsTr("Use the desktop palette, accent and system font.")
                : Theme.source === "live" ? qsTr("Colors update when the palette file changes.") : ""
        }
        SettingRow {
            id: picker
            objectName: "themePicker"
            visible: Theme.source === "palette"
            title: Api.t("settings_group_theme")
            subtitle: Api.t("theme_description")
            setting: "theme"
            readonly property string value: gallery.names.includes(Theme.themeName) ? Theme.themeName : "default"
            Dropdown {
                text: gallery.label(picker.value)
                onClicked: gallery.open()
            }
            ThemeGallery { id: gallery }
        }
        PathRow {
            visible: Theme.source === "live"
            title: Api.t("live_theme_file")
            setting: "liveThemePath"
            actionText: Api.t("choose_palette")
            subtitle: Store.config.liveThemePath || (visible ? Daemon.defaultPalettePath() : "")
            filter: "JSON (*.json)"
        }
        PathRow {
            title: Api.t("custom_font")
            subtitle: Store.config.customFontPath && Theme.namedFont
                ? Api.t("custom_font_overridden", { font: Theme.namedFont }) : Store.config.customFontPath || ""
            actionText: Api.t("choose_font")
            setting: "customFontPath"
            filter: "Fonts (*.ttf *.otf *.woff *.woff2)"
        }
        SettingSwitch { visible: Theme.supportsBackdrop; title: Api.t("cover_art_background"); subtitle: Api.t("cover_art_background_description"); setting: "coverArtBackground" }
        PathRow {
            visible: Theme.supportsBackdrop
            title: Api.t("custom_background")
            actionText: Api.t("choose_image")
            setting: "customBackgroundPath"
            filter: "Images (*.jpg *.jpeg *.png *.webp *.avif)"
        }
        SettingSlider {
            visible: Theme.backdrop
            title: Api.t("cover_art_darkening")
            setting: "coverArtDarkening"
            step: 5
            to: 95
            format: value => value + "%"
            onCommitted: value => Store.setConfig("coverArtDarkening", value)
        }
        SettingSlider {
            visible: Theme.backdrop
            title: Api.t("cover_art_blur")
            setting: "coverArtBlur"
            step: 5
            to: 100
            format: value => value + " px"
            onCommitted: value => Store.setConfig("coverArtBlur", value)
        }
        SettingRow {
            title: qsTr("Setup")
            subtitle: qsTr("Go through the first-run choices again.")
            TextButton {
                kind: "tonal"
                text: qsTr("Run Setup")
                onClicked: Nav.setupRequested()
            }
        }
    }

    SettingsCard {
        title: qsTr("Updates")
        SettingSwitch {
            title: qsTr("Check for updates automatically")
            setting: "autoCheckUpdates"
        }
        SettingRow {
            title: pane.update.available ? qsTr("Version %1 is available").arg(pane.update.available.version)
                : pane.update.downloading ? qsTr("Downloading %1").arg(pane.update.downloading.version)
                : pane.update.ready !== undefined ? qsTr("Ready to install")
                : pane.update.failed ? qsTr("Couldn't update to %1").arg(pane.update.failed.version)
                : qsTr("Up to date")
            subtitle: qsTr("Kopuz checks its releases on GitHub.")
            TextButton {
                visible: !!pane.update.available && pane.update.available.installable
                text: Api.t("plugin_install")
                onClicked: Api.call("InstallUpdate", {})
            }
            TextButton {
                visible: !!pane.update.available && !pane.update.available.installable
                kind: "tonal"
                text: qsTr("Get It")
                onClicked: Qt.openUrlExternally(pane.update.available.releaseUrl)
            }
            TextButton {
                visible: pane.update.ready !== undefined
                text: qsTr("Restart to Update")
                onClicked: Api.call("InstallUpdate", {})
            }
            TextButton {
                visible: !pane.update.available && pane.update.ready === undefined && !pane.update.downloading
                kind: "tonal"
                text: pane.checking ? qsTr("Checking") : qsTr("Check Now")
                disabled: !!pane.checking
                onClicked: {
                    pane.checking = "yes"
                    Api.call("CheckForUpdate", {}, reply => {
                        Store.update = reply
                        pane.checking = ""
                    }, () => pane.checking = "")
                }
            }
        }
    }

    SettingsCard {
        title: Api.t("library")
        footer: pane.job ? qsTr("%1: %2").arg(pane.jobTitle(pane.job.kind)).arg(pane.job.message || (pane.job.total ? qsTr("%1 of %2").arg(pane.job.current || 0).arg(pane.job.total) : pane.job.phase)) : ""
        SettingSwitch {
            title: qsTr("Fetch missing artwork automatically")
            setting: "autoFetchCovers"
        }
        SettingChoice {
            visible: !!Store.capabilities.sync
            title: qsTr("Sync with the server")
            setting: "syncIntervalMinutes"
            options: [
                { value: 0, label: Api.t("sync_interval_never") },
                { value: 15, label: qsTr("Every 15 minutes") },
                { value: 30, label: qsTr("Every 30 minutes") },
                { value: 60, label: qsTr("Every hour") },
                { value: 360, label: qsTr("Every 6 hours") },
                { value: 1440, label: qsTr("Every day") }
            ]
        }
        SettingRow {
            visible: !!Store.capabilities.scanFolders || !!Store.capabilities.sync
            title: qsTr("Refresh the library")
            subtitle: qsTr("Look again for songs that were added, changed or removed.")
            disabled: !!pane.job
            TextButton {
                visible: !!Store.capabilities.scanFolders
                kind: "tonal"
                text: qsTr("Rescan")
                onClicked: Store.startJob("JOB_KIND_SCAN")
            }
            TextButton {
                visible: !!Store.capabilities.sync
                kind: "tonal"
                text: qsTr("Sync Now")
                onClicked: Store.startJob("JOB_KIND_LIBRARY_SYNC")
            }
        }
        LinearProgress {
            Layout.fillWidth: true
            Layout.leftMargin: 20
            Layout.rightMargin: 20
            Layout.bottomMargin: 12
            visible: !!pane.job
            value: pane.job && pane.job.total ? (pane.job.current || 0) / pane.job.total : -1
        }
    }

    Loader {
        Layout.fillWidth: true
        active: Theme.source === "palette"
        visible: active
        sourceComponent: CommunityThemes {}
    }

    SettingsCard {
        title: qsTr("Network")
        SettingSwitch {
            title: qsTr("Work offline")
            subtitle: Store.network.internetDown ? qsTr("The internet is unreachable. Kopuz plays what it has offline until it's back.")
                : qsTr("Play only music that's on this computer or saved for offline listening.")
            value: Store.network.offlineMode === "OFFLINE_MODE_REQUESTED"
            onToggled: value => Api.call("SetOffline", { offline: value }, reply => Store.network = reply)
        }
    }

    SettingsCard {
        title: Api.t("offline_mark")
        SettingSwitch {
            title: qsTr("Keep recently played songs offline")
            subtitle: qsTr("Streamed songs stay on this computer so they play without a connection.")
            setting: "offlineCacheEnabled"
            fallback: true
        }
        SettingChoice {
            title: qsTr("Use up to")
            setting: "offlineCacheMaxBytes"
            options: {
                const list = [1, 2, 5, 10, 20, 50].map(gigabytes => ({ value: gigabytes * 1073741824, label: Api.bytes(gigabytes * 1073741824) }))
                const stored = Store.config.offlineCacheMaxBytes
                if (stored && !list.some(option => option.value === stored))
                    list.push({ value: stored, label: Api.bytes(stored) })
                return list
            }
        }
        SettingChoice {
            title: Api.t("library_column_quality")
            setting: "offlineQuality"
            options: [
                { value: "OFFLINE_QUALITY_KBPS128", label: qsTr("128 kbps") },
                { value: "OFFLINE_QUALITY_KBPS160", label: qsTr("160 kbps") },
                { value: "OFFLINE_QUALITY_KBPS192", label: qsTr("192 kbps") },
                { value: "OFFLINE_QUALITY_KBPS256", label: qsTr("256 kbps") },
                { value: "OFFLINE_QUALITY_KBPS320", label: qsTr("320 kbps") },
                { value: "OFFLINE_QUALITY_ORIGINAL", label: qsTr("Original") }
            ]
        }
        SettingRow {
            visible: !!pane.cache
            title: qsTr("In use")
            subtitle: pane.cache ? Api.plural(qsTr("%1 song"), qsTr("%1 songs"), pane.cache.tracks) + ", " + Api.bytes(pane.cache.usedBytes) : ""
            TextButton {
                kind: "outlined"
                text: Api.t("clear")
                disabled: !pane.cache || pane.cache.tracks === 0
                onClicked: Api.call("ClearOfflineCache", {}, () => pane.loadCache())
            }
        }
    }

    SettingsCard {
        title: Api.t("menu_window")
        SettingSwitch {
            title: qsTr("Minimize to tray")
            subtitle: qsTr("Closing the window hides Kopuz to the tray, so playback keeps running.")
            setting: "minimizeToTray"
        }
        SettingSwitch {
            visible: Theme.material
            title: qsTr("Top bar")
            subtitle: qsTr("Back, forward and a search bar above the page.")
            value: Store.materialTopBar
            onToggled: value => Store.setMaterialTopBar(value)
        }
        SettingSlider {
            title: qsTr("Now Playing size")
            subtitle: qsTr("The cover, title and lyrics in the full player. Ctrl+= and Ctrl+- change it there too.")
            from: 0.7
            to: 1.8
            step: 0.05
            value: Store.nowPlayingScale
            format: value => Math.round(value * 100) + "%"
            onCommitted: value => Store.setNowPlayingScale(value)
        }
    }

    SettingsCard {
        title: Api.t("interface_motion")
        SettingSwitch {
            title: qsTr("Reduce animations")
            setting: "reduceAnimations"
            subtitle: on ? Api.t("interface_motion_overridden") : qsTr("Turn off transitions and animated playback indicators.")
        }
    }

    function jobTitle(kind) {
        switch (kind) {
        case "JOB_KIND_SCAN": return qsTr("Scanning")
        case "JOB_KIND_LIBRARY_SYNC": return qsTr("Syncing the library")
        case "JOB_KIND_FAVORITES_SYNC": return qsTr("Syncing favorites")
        case "JOB_KIND_PLAYLIST_SYNC": return qsTr("Syncing playlists")
        case "JOB_KIND_DOWNLOAD": return qsTr("Downloading")
        case "JOB_KIND_URL_DOWNLOAD": return qsTr("Downloading")
        case "JOB_KIND_AUDIO_RIP": return qsTr("Ripping audio")
        default: return qsTr("Working")
        }
    }
}
