import QtQuick
import QtQuick.Layouts

/// Remote access, Kopuz Hub, and what to tell a bug report.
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
                placeholder: qsTr("Off")
                onCommitted: value => Store.setConfig("listenAddress", value)
            }
        }
    }

    SettingsCard {
        title: qsTr("Kopuz Hub")
        SettingRow {
            title: qsTr("Server")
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
            visible: !!pane.status
            title: qsTr("Version")
            subtitle: pane.status ? pane.status.version || qsTr("Unknown") : ""
        }
        SettingRow {
            visible: !!pane.status
            title: qsTr("Running for")
            subtitle: pane.status ? Api.duration(pane.status.uptimeSecs || 0) : ""
        }
    }
}
