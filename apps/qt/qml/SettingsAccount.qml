import QtQuick
import QtQuick.Layouts

/// The Kopuz Hub account: signing in, sync, the account key and devices, then Jam once signed in.
SettingsPane {
    id: pane
    property bool creating: false
    property bool working: false
    property string error
    property var devices: []
    property var sync: null
    property var key: null

    Component.onCompleted: {
        Hub.load()
        loadAccount()
    }
    Connections {
        target: Hub
        function onSignedInChanged() { pane.loadAccount() }
    }

    function loadAccount() {
        if (!Hub.signedIn)
            return
        Api.call("HubListDevices", {}, reply => pane.devices = reply.devices || [], () => {})
        Api.call("GetHubSyncStatus", {}, reply => pane.sync = reply, () => {})
        Api.call("GetHubAccountKeyStatus", {}, reply => pane.key = reply, () => {})
    }

    function auth(name, request) {
        working = true
        error = ""
        Api.call(name, request, result => {
            pane.working = false
            secret.text = ""
            if (result.linkedExistingAccount)
                Store.raise(qsTr("Linked to your existing account"))
            Hub.load()
        }, failure => {
            pane.working = false
            pane.error = failure.message
        })
    }

    function submit() {
        if (!email.text || !secret.text)
            return
        if (creating)
            auth("HubRegister", { email: email.text, password: secret.text, displayName: display.text })
        else
            auth("HubLogin", { email: email.text, password: secret.text })
    }

    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: !Hub.status
    }

    SettingsCard {
        visible: !!Hub.status && !Hub.signedIn
        title: qsTr("Kopuz Hub")
        footer: qsTr("An account syncs your favorites, playlists and history between devices, and lets you listen together in a Jam.")

        Segmented {
            Layout.fillWidth: true
            Layout.margins: 16
            options: [{ value: false, label: qsTr("Sign In") }, { value: true, label: qsTr("Create Account") }]
            value: pane.creating
            onChosen: value => pane.creating = value
        }
        TextInputField {
            id: display
            Layout.fillWidth: true
            Layout.leftMargin: 16
            Layout.rightMargin: 16
            visible: pane.creating
            placeholder: qsTr("Name")
        }
        TextInputField {
            id: email
            Layout.fillWidth: true
            Layout.leftMargin: 16
            Layout.rightMargin: 16
            Layout.topMargin: 8
            placeholder: qsTr("Email")
        }
        TextInputField {
            id: secret
            Layout.fillWidth: true
            Layout.leftMargin: 16
            Layout.rightMargin: 16
            Layout.topMargin: 8
            placeholder: qsTr("Password")
            secret: true
            onCommitted: pane.submit()
        }
        Text {
            Layout.fillWidth: true
            Layout.margins: 16
            visible: pane.error.length > 0
            text: pane.error
            color: Theme.error
            wrapMode: Text.Wrap
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.margins: 16
            Text {
                text: qsTr("Or continue with")
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.normal
            }
            Repeater {
                model: [
                    { id: "HUB_OAUTH_PROVIDER_APPLE", label: "Apple" },
                    { id: "HUB_OAUTH_PROVIDER_GOOGLE", label: "Google" },
                    { id: "HUB_OAUTH_PROVIDER_FACEBOOK", label: "Facebook" }
                ]
                delegate: TextButton {
                    required property var modelData
                    kind: "outlined"
                    text: modelData.label
                    disabled: pane.working
                    onClicked: pane.auth("HubOauthLogin", { provider: modelData.id })
                }
            }
            Item { Layout.fillWidth: true }
            TextButton {
                text: pane.creating ? qsTr("Create Account") : qsTr("Sign In")
                disabled: pane.working || !email.text || !secret.text || (pane.creating && !display.text)
                onClicked: pane.submit()
            }
        }
    }

    SettingsCard {
        id: hubCard
        visible: Hub.signedIn
        title: qsTr("Kopuz Hub")
        readonly property var user: Hub.status && Hub.status.user ? Hub.status.user : ({})
        SettingRow {
            title: hubCard.user.displayName || hubCard.user.email || ""
            subtitle: (hubCard.user.email || "") + (Hub.status ? "  ·  " + Hub.status.hubUrl : "")
            TextButton {
                kind: "outlined"
                icon: "logout"
                text: qsTr("Sign Out")
                onClicked: Api.call("HubLogout", {}, () => Hub.load())
            }
        }
    }

    SettingsCard {
        visible: Hub.signedIn
        title: qsTr("Sync")
        footer: pane.sync && pane.sync.lastError ? pane.sync.lastError : ""
        SettingRow {
            title: !pane.sync ? "" : !pane.sync.enabled ? qsTr("Off") : pane.sync.syncing ? qsTr("Syncing") : pane.sync.connected ? qsTr("Connected") : qsTr("Not connected")
            subtitle: pane.sync && pane.sync.lastSyncedAtUnix > 0 ? qsTr("Last synced %1").arg(Api.ago(pane.sync.lastSyncedAtUnix)) + (pane.sync.pendingOps > 0 ? "  ·  " + qsTr("%1 waiting to send").arg(pane.sync.pendingOps) : "") : ""
            TextButton {
                kind: "tonal"
                icon: "sync"
                text: qsTr("Sync Now")
                disabled: !pane.sync || !pane.sync.enabled || pane.sync.syncing
                onClicked: Api.call("HubSyncNow", {}, reply => pane.sync = reply)
            }
        }
    }

    SettingsCard {
        visible: Hub.signedIn
        title: qsTr("Account key")
        footer: pane.key && pane.key.present ? "" : qsTr("Your account key encrypts what syncs. Create one on your first device, then import its recovery code on the others.")
        SettingRow {
            visible: !!pane.key && pane.key.present
            title: qsTr("Fingerprint")
            subtitle: pane.key ? pane.key.fingerprint : ""
            TextButton {
                kind: "tonal"
                text: qsTr("Copy Recovery Code")
                onClicked: Api.call("ExportHubAccountKey", {}, reply => Nav.copy(reply.recoveryCode, qsTr("Recovery code copied")))
            }
        }
        SettingRow {
            visible: !pane.key || !pane.key.present
            title: qsTr("No key on this device")
            TextButton {
                kind: "outlined"
                text: qsTr("Import")
                onClicked: importer.open()
            }
            TextButton {
                text: qsTr("Create Key")
                onClicked: Api.call("CreateHubAccountKey", {}, reply => pane.key = reply)
            }
        }
    }

    SettingsCard {
        visible: Hub.signedIn && pane.devices.length > 0
        title: qsTr("Devices")
        Repeater {
            model: pane.devices
            delegate: SettingRow {
                required property var modelData
                title: modelData.name
                subtitle: modelData.isCurrent ? qsTr("This device") : modelData.lastSeenAtUnix > 0 ? qsTr("Seen %1").arg(Api.ago(modelData.lastSeenAtUnix)) : modelData.platform
                TextButton {
                    visible: !modelData.isCurrent
                    kind: "text"
                    text: qsTr("Remove")
                    onClicked: Api.call("HubRevokeDevice", { deviceId: modelData.deviceId }, () => pane.loadAccount())
                }
            }
        }
    }

    JamCard {
        visible: Hub.signedIn
    }

    Dialog {
        id: importer
        title: qsTr("Import account key")
        onOpened: code.text = ""
        Text {
            Layout.fillWidth: true
            text: qsTr("Paste the recovery code from a device that already has the key.")
            color: Theme.m3onSurfaceVariant
            wrapMode: Text.Wrap
        }
        TextInputField {
            id: code
            Layout.fillWidth: true
            placeholder: qsTr("Recovery code")
            secret: true
        }
        actions: [
            TextButton { kind: "text"; text: qsTr("Cancel"); onClicked: importer.close() },
            TextButton {
                text: qsTr("Import")
                disabled: !code.text
                onClicked: Api.call("ImportHubAccountKey", { recoveryCode: code.text }, reply => {
                    pane.key = reply
                    importer.close()
                })
            }
        ]
    }
}
