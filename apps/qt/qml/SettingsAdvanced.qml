import QtQuick
import QtQuick.Layouts
import Kopuz

SettingsPane {
    id: pane
    property var status: null

    Component.onCompleted: Api.call("GetStatus", {}, reply => pane.status = reply, () => {})

    SettingsCard {
        title: qsTr("Remote access")
        footer: qsTr("Let other devices reach this Kopuz at an address like 0.0.0.0:7878. Leave it empty to keep Kopuz on this computer only.")
        SettingRow {
            title: qsTr("Address")
            setting: "listenAddress"
            TextInputField {
                Layout.preferredWidth: 220
                text: Store.config.listenAddress || ""
                placeholder: qsTr("Local only")
                onCommitted: value => Store.setConfig("listenAddress", value)
            }
        }
    }

    SettingsCard {
        title: qsTr("Kopuz Hub")
        SettingRow {
            title: Api.t("server")
            setting: "hubUrl"
            TextInputField {
                Layout.preferredWidth: 260
                text: Store.config.hubUrl || ""
                placeholder: "https://hub.kopuz.moe"
                onCommitted: value => Store.setConfig("hubUrl", value)
            }
        }
        SettingSwitch {
            title: qsTr("Sync favorites and playlists")
            setting: "hubSyncEnabled"
        }
        SettingSwitch {
            title: qsTr("Allow remote control from other devices")
            setting: "hubRemoteControlEnabled"
        }
    }

    SettingsCard {
        title: Api.t("logs")
        SettingSwitch {
            title: Api.t("enable_tracing")
            subtitle: Api.t("enable_tracing_description")
            setting: "tracingEnabled"
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spacing.large
            Layout.rightMargin: Theme.spacing.large
            Layout.bottomMargin: Theme.spacing.normal
            spacing: Theme.spacing.small
            Icon { name: "error"; color: Theme.warning; size: Theme.font.larger }
            AppText {
                Layout.fillWidth: true
                text: Api.t("tracing_warning")
                wrapMode: Text.Wrap
                color: Theme.m3onSurfaceVariant
            }
        }
        SettingRow {
            title: Api.t("open_logs_folder")
            TextButton {
                text: qsTr("Open")
                kind: "tonal"
                onClicked: {
                    const error = Daemon.openLogs()
                    if (error)
                        Store.raise(Api.t("logs_open_failed", { error: error }), "NOTICE_LEVEL_ERROR")
                }
            }
        }
        SettingRow {
            title: Api.t("export_logs")
            TextButton {
                text: qsTr("Export")
                kind: "tonal"
                onClicked: Nav.fileRequested({
                    title: Api.t("export_logs"), save: true, name: "kopuz-logs.txt",
                    done: path => {
                        const error = Daemon.exportLogs(path)
                        if (error)
                            Store.raise(Api.t("logs_export_failed", { error: error }), "NOTICE_LEVEL_ERROR")
                        else
                            Store.raise(Api.t("logs_exported"))
                    }
                })
            }
        }
    }

    SettingsCard {
        title: Api.t("track_version")
        SettingRow {
            readonly property string info: Daemon.buildInfo()
            title: info.split("\n")[0]
            subtitle: info.split("\n").slice(1).join("\n")
            IconButton {
                objectName: "copyBuildInfo"
                icon: "copy"
                tip: Api.t("copy")
                onClicked: Nav.copy(Daemon.buildInfo(), Api.t("playback_details_copied"))
            }
        }
        SettingRow {
            visible: !!pane.status
            title: Api.t("daemon_version")
            subtitle: pane.status ? pane.status.version || qsTr("Unknown") : ""
        }
        SettingRow {
            visible: !!pane.status
            title: qsTr("Running for")
            subtitle: pane.status ? Api.duration(pane.status.uptimeSecs || 0) : ""
        }
    }
}
