import QtQuick
import QtQuick.Layouts
import Kopuz

SettingsPane {
    id: pane
    property string setupSection: ""
    property var cache: null
    property string cacheFailure: ""
    property int cacheRequest: 0
    readonly property string usage: cache ? Api.t("offline_cache_used", {
        used: Api.bytes(cache.usedBytes), max: Api.bytes(Store.config.offlineCacheMaxBytes)
    }) : ""
    property bool checking: false

    readonly property var job: Object.values(Store.jobs)[0] || null
    readonly property var update: Store.update || ({})
    readonly property var offer: update.failed || update.available || null

    Component.onCompleted: loadCache()
    function loadCache() {
        if (setupSection === "theme") return
        const mine = ++cacheRequest
        cacheFailure = ""
        Api.call("GetOfflineCacheStatus", {}, reply => {
            if (mine === pane.cacheRequest) pane.cache = reply
        }, error => {
            if (mine === pane.cacheRequest) pane.cacheFailure = error.message || Api.t("settings_read_failed")
        })
    }
    readonly property int tracksGeneration: Store.generation("TABLE_TRACKS")
    onTracksGenerationChanged: if (tracksGeneration > 0) loadCache()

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
        visible: pane.setupSection !== "library"
        title: Api.t("appearance")
        SettingChoice {
            visible: !pane.setupSection
            title: Api.t("language")
            setting: "language"
            objectName: "settingsLanguage"
            value: Store.config.language || "auto"
            options: [{value:"auto", label:Api.t("language_auto")}].concat(
                JSON.parse(Daemon.languages()).map(pair => ({value: pair[0], label: pair[1]})))
        }
        SettingChoice {
            visible: !pane.setupSection
            objectName: "settingsUiStyle"
            title: Api.t("ui_style")
            lockKey: "uiStyle"
            preferenceLock: "customStyle"
            value: Theme.styleValue
            options: Theme.styles
            onChosen: value => Theme.selectStyle(value)
        }
        SettingRow {
            visible: !pane.setupSection
            title: Api.t("theme_editor")
            TextButton {
                text: Api.t("marketplace_theme_open_editor")
                icon: "edit"
                kind: "tonal"
                onClicked: ThemeLibrary.editRequested("")
            }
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
            title: Api.t("qt_theme_source")
            preference: "themeSource"
            lockKey: "theme"
            value: Theme.source
            options: [
                { value: "desktop", label: Api.t("mac_follow_the_system") },
                { value: "palette", label: Api.t("qt_themes") },
                { value: "cover", label: Api.t("mac_album_artwork") },
                { value: "gradient", label: Api.t("album_art_gradient") },
                { value: "live", label: Api.t("live_theme") }
            ]
            onChosen: choice => {
                if (choice === "cover" || choice === "desktop" || choice === "live")
                    UiPrefs.set("accent", "auto")
            }
            subtitle: Theme.system ? Api.t("qt_desktop")
                : Theme.source === "live" ? Api.t("mac_reload_a_theme_file_when_it_changes") : ""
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
            subtitle: Theme.paletteStatus
            filter: Api.t("qt_json_format") + " (*.json)"
        }
        PathRow {
            title: Api.t("custom_font")
            subtitle: Store.config.customFontPath && Theme.namedFont
                ? Api.t("custom_font_overridden", { font: Theme.namedFont }) : Store.config.customFontPath || ""
            actionText: Api.t("choose_font")
            setting: "customFontPath"
            filter: Api.t("qt_fonts") + " (*.ttf *.otf *.woff *.woff2)"
        }
        SettingSwitch { visible: Theme.supportsBackdrop; title: Api.t("cover_art_background"); subtitle: Api.t("cover_art_background_description"); setting: "coverArtBackground" }
        PathRow {
            visible: Theme.supportsBackdrop
            title: Api.t("custom_background")
            actionText: Api.t("choose_image")
            setting: "customBackgroundPath"
            filter: Api.t("qt_images") + " (*.jpg *.jpeg *.png *.webp *.avif)"
        }
        SettingSlider {
            visible: Theme.backdrop
            title: Api.t("cover_art_darkening")
            setting: "coverArtDarkening"
            step: 5
            to: 95
            format: value => value + "%"
        }
        SettingSlider {
            visible: Theme.backdrop
            title: Api.t("cover_art_blur")
            setting: "coverArtBlur"
            step: 5
            to: 100
            format: value => value + " px"
        }
        SettingRow {
            visible: !pane.setupSection
            title: Api.t("mac_setup")
            subtitle: Api.t("qt_setup")
            TextButton {
                kind: "tonal"
                text: Api.t("onboarding_run_again")
                onClicked: Nav.setupRequested()
            }
        }
    }

    SettingsCard {
        visible: pane.setupSection === ""
        title: Api.t("mac_updates")
        SettingSwitch {
            title: Api.t("mac_check_for_updates_automatically")
            setting: "autoCheckUpdates"
        }
        SettingRow {
            title: pane.update.available ? Api.t("update_banner_message", { version: pane.update.available.version })
                : pane.update.downloading ? Api.t("update_downloading", { version: pane.update.downloading.version })
                : pane.update.ready !== undefined ? Api.t("update_restarting")
                : pane.update.failed ? Api.t("update_failed", { version: pane.update.failed.version })
                : Api.t("mac_up_to_date")
            subtitle: Api.t("mac_kopuz_asks_github_for_the_latest_release")
            TextButton {
                objectName: "updateInstall"
                visible: !!pane.offer && !!pane.offer.installable && !pane.update.downloading && pane.update.ready === undefined
                disabled: Store.updateRequested
                text: Api.t(pane.update.failed ? "update_retry" : "update_install")
                onClicked: Store.installUpdate()
            }
            TextButton {
                objectName: "updateRelease"
                visible: !!pane.offer?.releaseUrl
                kind: "tonal"
                text: Api.t("view_release")
                onClicked: Qt.openUrlExternally(pane.offer.releaseUrl)
            }
            TextButton {
                objectName: "updateCheck"
                visible: !pane.update.available && pane.update.ready === undefined && !pane.update.downloading
                kind: "tonal"
                text: pane.checking ? Api.t("source_state_checking") : Api.t("mac_check_now")
                disabled: pane.checking
                onClicked: {
                    pane.checking = true
                    Api.call("CheckForUpdate", {}, reply => {
                        Store.update = reply
                        if (pane) pane.checking = false
                        const found = reply?.failed || reply?.available || null
                        if (found) {
                            Nav.manualUpdateVersion = found.version || ""
                            Nav.manualUpdateCheck += 1
                        } else if (!reply?.downloading && reply?.ready === undefined) {
                            Store.raise(Api.t("mac_up_to_date"))
                        }
                    }, error => {
                        if (pane) pane.checking = false
                        Store.raise(error.message, "NOTICE_LEVEL_ERROR")
                    })
                }
            }
        }
    }

    SettingsCard {
        visible: pane.setupSection !== "theme"
        title: Api.t("library")
        footer: pane.job ? Api.t("qt_status", { label: Store.jobName(pane.job.kind), value: pane.job.message || (pane.job.total ? Api.t("first_run_progress", { current: pane.job.current || 0, total: pane.job.total }) : pane.job.phase) }) : ""
        SettingSwitch {
            title: Api.t("mac_fetch_missing_artwork_automatically")
            lockKey: "autoFetchCovers"
            value: ArtworkSettings.answers.auto_fetch_covers !== undefined
                ? ArtworkSettings.answers.auto_fetch_covers === "true"
                : !!Store.config.autoFetchCovers
            onToggled: value => ArtworkSettings.save("auto_fetch_covers", value ? "true" : "false")
        }
        SettingChoice {
            objectName: "syncInterval"
            visible: !!Store.capabilities.sync || !!Store.capabilities.scanFolders
            title: Api.t("sync_interval")
            setting: "syncIntervalMinutes"
            value: Store.config.syncIntervalMinutes || 0
            options: {
                const times = [0, 15, 30, 60, 360, 720, 1440, 10080]
                if (!times.includes(value)) times.push(value)
                return times.sort((a,b) => a - b).map(minutes => ({
                    value: minutes,
                    label: !minutes ? Api.t("sync_interval_never")
                        : minutes % 60 ? Api.t("sync_interval_minutes", {count:minutes})
                        : minutes % 1440 ? Api.t("sync_interval_hours", {count:minutes / 60})
                        : Api.t("sync_interval_days", {count:minutes / 1440})
                }))
            }
        }
        SettingRow {
            visible: !!Store.capabilities.scanFolders || !!Store.capabilities.sync
            title: Api.t("refresh_music_library")
            subtitle: Api.t("qt_rescan")
            disabled: !!pane.job
            TextButton {
                visible: !!Store.capabilities.scanFolders
                kind: "tonal"
                text: Api.t("mac_rescan")
                onClicked: Store.startJob("JOB_KIND_SCAN")
            }
            TextButton {
                visible: !!Store.capabilities.sync
                kind: "tonal"
                text: Api.t("hub_sync_now")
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

    SettingsCard {
        visible: pane.setupSection !== "theme"
        title: Api.t("mac_network")
        SettingSwitch {
            title: Api.t("mac_work_offline")
            subtitle: Store.network.internetDown ? Api.t("mac_the_internet_is_unreachable_kopuz_plays")
                : Api.t("offline_mode_description")
            value: Store.network.offlineMode === "OFFLINE_MODE_REQUESTED"
            onToggled: value => Api.call("SetOffline", { offline: value }, reply => Store.network = reply)
        }
    }

    SettingsCard {
        visible: pane.setupSection !== "theme"
        title: Api.t("offline_cache")
        SettingSwitch {
            title: Api.t("offline_cache_enabled")
            subtitle: Api.t("offline_cache_description")
            setting: "offlineCacheEnabled"
            fallback: true
        }
        SettingChoice {
            title: Api.t("offline_cache_max_size")
            setting: "offlineCacheMaxBytes"
            options: {
                const list = [1, 2, 5, 10, 20, 50].map(gigabytes => ({ value: gigabytes * 1000000000, label: Api.bytes(gigabytes * 1000000000) }))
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
                { value: "OFFLINE_QUALITY_KBPS128", label: Api.t("bitrate_kbps", { kbps: 128 }) },
                { value: "OFFLINE_QUALITY_KBPS160", label: Api.t("bitrate_kbps", { kbps: 160 }) },
                { value: "OFFLINE_QUALITY_KBPS192", label: Api.t("bitrate_kbps", { kbps: 192 }) },
                { value: "OFFLINE_QUALITY_KBPS256", label: Api.t("bitrate_kbps", { kbps: 256 }) },
                { value: "OFFLINE_QUALITY_KBPS320", label: Api.t("bitrate_kbps", { kbps: 320 }) },
                { value: "OFFLINE_QUALITY_ORIGINAL", label: Api.t("offline_quality_original") }
            ]
        }
        SettingRow {
            visible: !!pane.cache
            title: pane.usage
            TextButton {
                objectName: "clearCache"
                kind: "outlined"
                text: Api.t("offline_cache_clear")
                disabled: !pane.cache?.usedBytes
                onClicked: Nav.prompt({title:text, text:pane.usage, icon:"delete", destructive:true, confirm:Api.t("clear"),
                    done:() => Api.call("ClearOfflineCache", {}, () => pane.loadCache())})
            }
        }
        EmptyState {
            Layout.alignment: Qt.AlignHCenter
            visible: !!pane.cacheFailure
            title: Api.t("settings_read_failed")
            detail: pane.cacheFailure
            error: true
            onAction: pane.loadCache()
        }
    }

    SettingsCard {
        visible: pane.setupSection !== "library"
        title: Api.t("menu_window")
        SettingSwitch {
            title: Api.t("minimize_to_tray")
            subtitle: Api.t("qt_tray")
            setting: "minimizeToTray"
        }
        SettingSlider {
            title: Api.t("qt_player_size")
            subtitle: Api.t("qt_zoom")
            from: 0.7
            to: 1.8
            step: 0.05
            preferenceLock: "playerZoom"
            value: Store.nowPlayingScale
            format: value => Math.round(value * 100) + "%"
            onCommitted: value => Store.setNowPlayingScale(value)
        }
    }

    SettingsCard {
        visible: pane.setupSection !== "library"
        title: Api.t("interface_motion")
        SettingSwitch {
            title: Api.t("reduce_animations")
            setting: "reduceAnimations"
            subtitle: on ? Api.t("interface_motion_overridden") : Api.t("reduce_animations_description")
        }
    }
}
