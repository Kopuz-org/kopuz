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
                placeholder: Api.t("crossfade_off")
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
        title: qsTr("Diagnostics")
        SettingSwitch {
            title: qsTr("Detailed logging")
            subtitle: qsTr("Write a trace of what the music service does, for bug reports.")
            setting: "tracingEnabled"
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
        SettingRow {
            visible: !!pane.status
            title: Api.t("track_version")
            subtitle: pane.status ? pane.status.version || Api.t("unknown_genre") : ""
        }
        SettingRow {
            visible: !!pane.status
            title: qsTr("Running for")
            subtitle: pane.status ? Api.duration(pane.status.uptimeSecs || 0) : ""
        }
    }
}
