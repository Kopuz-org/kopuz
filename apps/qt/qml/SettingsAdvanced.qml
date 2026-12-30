import QtQuick
import QtQuick.Layouts
import Kopuz

SettingsPane {
    id: pane
    property var status: null

    Component.onCompleted: Api.retryRead("GetStatus", {}, reply => pane.status = reply)

    SettingsCard {
        title: Api.t("mac_remote_access")
        footer: Api.t("listen_address_description")
        SettingRow {
            title: Api.t("mac_address")
            setting: "listenAddress"
            TextInputField {
                Layout.preferredWidth: 220
                text: Store.config.listenAddress || ""
                placeholder: Api.t("qt_local")
                onCommitted: value => {
                    Store.setConfig("listenAddress", value)
                    text = Qt.binding(() => Store.config.listenAddress || "")
                }
            }
        }
    }

    SettingsCard {
        title: Api.t("logs")
        SettingSwitch {
            title: Api.t("enable_tracing")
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
                text: Api.t("palette_hint_open")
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
                text: Api.t("export")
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
        title: Api.t("mac_diagnostics")
        SettingSwitch {
            title: Api.t("log_collection")
            subtitle: Api.t("log_collection_description")
            setting: "logCollectionEnabled"
        }
        SettingRow {
            title: Api.t("log_collection_url")
            subtitle: Api.t("log_collection_url_description")
            setting: "logCollectionUrl"
            TextInputField {
                objectName: "logCollectionUrl"
                Layout.preferredWidth: 280
                text: Store.config.logCollectionUrl || ""
                placeholder: "https://logs.kopuz.moe"
                onCommitted: value => {
                    Store.setConfig("logCollectionUrl", value.trim())
                    text = Qt.binding(() => Store.config.logCollectionUrl || "")
                }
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
            subtitle: pane.status ? pane.status.version || Api.t("library_group_unknown") : ""
        }
        SettingRow {
            visible: !!pane.status
            title: Api.t("daemon_uptime")
            subtitle: pane.status ? Api.duration(pane.status.uptimeSecs || 0) : ""
        }
    }
}
