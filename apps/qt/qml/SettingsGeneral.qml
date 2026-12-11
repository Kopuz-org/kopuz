import QtQuick
import QtQuick.Layouts

/// The look, updates, the library, the network, offline listening and motion.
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

    SettingsCard {
        title: qsTr("Appearance")
        SettingChoice {
            title: qsTr("Style")
            subtitle: qsTr("Kopuz is the original look; Material 3 Expressive follows the cover that's playing.")
            setting: "uiStyle"
            value: Store.config.uiStyle === "UI_STYLE_MATERIAL3" ? "UI_STYLE_MATERIAL3" : "UI_STYLE_NORMAL"
            options: [
                { value: "UI_STYLE_NORMAL", label: qsTr("Kopuz") },
                { value: "UI_STYLE_MATERIAL3", label: qsTr("Material 3 Expressive") }
            ]
        }
        SettingChoice {
            visible: !Theme.material
            title: qsTr("Navigation")
            value: Nav.position
            options: [
                { value: "top", label: qsTr("Top bar") },
                { value: "left", label: qsTr("Sidebar") }
            ]
            onChosen: value => Nav.setPosition(value)
        }
        SettingChoice {
            visible: !Theme.material
            title: qsTr("Theme")
            setting: "theme"
            value: Store.config.theme || "default"
            options: Palettes.order.map(name => ({ value: name, label: name }))
                .concat(Object.keys(Store.config.customThemes || {}).map(name => ({ value: name, label: name })))
                .concat([{ value: "album-art", label: qsTr("From the cover") }])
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
                text: qsTr("Install")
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
        title: qsTr("Library")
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
                { value: 0, label: qsTr("Never") },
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
        title: qsTr("Offline")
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
            title: qsTr("Quality")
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
                text: qsTr("Clear")
                disabled: !pane.cache || pane.cache.tracks === 0
                onClicked: Api.call("ClearOfflineCache", {}, () => pane.loadCache())
            }
        }
    }

    SettingsCard {
        title: qsTr("Motion")
        SettingSwitch {
            title: qsTr("Reduce animations")
            setting: "reduceAnimations"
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
