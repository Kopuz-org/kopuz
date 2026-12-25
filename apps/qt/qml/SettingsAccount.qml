pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

SettingsPane {
    id: pane
    property bool creating: false
    property bool working: false
    property bool revealPassword: false
    property string error
    property var devices: []
    property var sync: null
    property var key: null
    property string keyError
    // A string only notifies when the address itself changes, so unrelated updates keep a half-typed one.
    readonly property string hubAddress: Store.config.hubUrl || Hub.status?.hubUrl || ""
    property var passkeys: []
    property string recovery
    property bool exporting: false
    property bool replacingKey: false
    property int exportRequest: 0
    property int read: 0
    property int syncRead: 0
    readonly property var providers: [
        {id:"HUB_OAUTH_PROVIDER_APPLE", label:Api.t("qt_apple")},
        {id:"HUB_OAUTH_PROVIDER_GOOGLE", label:Api.t("qt_google")},
        {id:"HUB_OAUTH_PROVIDER_FACEBOOK", label:Api.t("qt_facebook")}
    ]
    readonly property string account: JSON.stringify([Hub.signedIn, Hub.isPublic, Store.config.hubUrl, Hub.status?.hubUrl, Hub.status?.user?.userId])
    readonly property string linked: (Hub.status?.user?.linkedIdentities || []).map(identity =>
        providers.find(row => row.id === identity.provider)?.label).filter(Boolean).join(", ")
    readonly property string syncSummary: !Store.config.hubSyncEnabled ? Api.t("hub_sync_status_off")
        : !Hub.signedIn ? Api.t("source_signed_out") : !key?.present ? Api.t("hub_key_needed")
        : sync?.syncing ? Api.t("hub_sync_status_syncing")
        : sync?.lastError ? Api.t("settings_read_failed")
        : sync?.pendingOps > 0 ? Api.t("hub_sync_status_pending",{count:Number(sync.pendingOps)})
        : Api.t("hub_sync_status_synced")

    property bool initialized: false
    Component.onCompleted: {
        initialized = true
        Hub.load()
        loadAccount()
    }
    onAccountChanged: {
        hideRecovery()
        replacingKey = false
        if (initialized) {
            code.text = secret.text = ""
            revealPassword = false
        }
        devices = []
        passkeys = []
        sync = key = null
        if (initialized) Qt.callLater(loadAccount)
    }
    readonly property bool shown: visible && enabled
    onShownChanged: if (initialized && !shown) {
        hideRecovery()
        replacingKey = false
        revealPassword = false
        secret.text = ""
        code.text = ""
    }
    Timer {
        interval: 3000
        repeat: true
        running: pane.shown && Hub.signedIn && !!Store.config.hubSyncEnabled
        onTriggered: pane.readSync(false)
    }
    function loadAccount() {
        const mine = ++read
        keyError = ""
        if (!Hub.signedIn) return
        const current = account
        function apply(method, update) {
            Api.call(method, {}, reply => {
                if (pane && mine === pane.read && current === pane.account) update(reply)
            }, error => {
                if (!pane || mine !== pane.read || current !== pane.account) return
                if (method === "GetHubAccountKeyStatus") pane.keyError = error.message
                else Store.raise(error.message, "NOTICE_LEVEL_ERROR")
            })
        }
        apply("HubListDevices", reply => pane.devices = reply.devices || [])
        apply("GetHubAccountKeyStatus", reply => pane.key = reply)
        if (!Hub.isPublic) apply("HubListPasskeys", reply => pane.passkeys = reply.passkeys || [])
        readSync(false)
    }
    function readSync(now) {
        const mine = ++syncRead
        const current = account
        if (now) sync = Object.assign({},sync,{syncing:true})
        Api.call(now ? "HubSyncNow" : "GetHubSyncStatus", {}, reply => {
            if (pane && mine === pane.syncRead && current === pane.account) pane.sync = reply
        }, failure => {
            if (pane && mine === pane.syncRead && current === pane.account)
                pane.sync = {lastError:failure.message}
        })
    }
    function hideRecovery() {
        ++exportRequest
        exporting = false
        recovery = ""
    }
    function showRecovery() {
        if (!shown || !Hub.signedIn || !key?.present || exporting) return
        const mine = ++exportRequest
        exporting = true
        Api.call("ExportHubAccountKey", {}, result => {
            if (!pane || mine !== pane.exportRequest) return
            pane.exporting = false
            pane.recovery = result.recoveryCode
        }, failure => {
            if (!pane || mine !== pane.exportRequest) return
            pane.exporting = false
            Store.raise(failure.message, "NOTICE_LEVEL_ERROR")
        })
    }
    function auth(name, request) {
        if (working) return
        working = true
        revealPassword = false
        error = ""
        Api.call(name, request, result => {
            if (pane) {
                pane.working = false
                secret.text = ""
            }
            if (result.linkedExistingAccount) Store.raise(Api.t("hub_linked_existing_account"))
            Hub.load()
        }, failure => {
            if (!pane) return
            pane.working = false
            pane.error = failure.message
        })
    }
    function submit() {
        if (working || !email.text.trim() || !secret.text) return
        const request = {email:email.text.trim(), password:secret.text}
        if (creating) request.displayName = display.text.trim()
        auth(creating ? "HubRegister" : "HubLogin",request)
    }
    function remove(item, device) {
        const current = account
        const action = Api.t(device ? "hub_revoke_device" : "delete")
        const id = device ? item.deviceId : item.id
        Nav.prompt({
            title:action, text:[item.name,item.platform].filter(Boolean).join(" · "),
            icon:device ? "person" : "key", confirm:action, destructive:true,
            done: () => {
                if (!pane || pane.account !== current || !Hub.signedIn) return
                Api.call(device ? "HubRevokeDevice" : "HubDeletePasskey",
                    device ? {deviceId:id} : {passkeyId:id}, () => { if (pane) pane.loadAccount() })
            }
        })
    }
    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: !Hub.status && !Hub.failure
    }
    EmptyState {
        Layout.alignment: Qt.AlignHCenter
        visible: !!Hub.failure
        error: true
        title: Api.t("settings_read_failed")
        detail: Hub.failure
        onAction: Hub.load()
    }
    SettingsCard {
        title: Api.t("hub_account")
        footer: Api.t(Hub.isPublic ? "hub_public_description" : "hub_account_description")
        SettingRow {
            title: Api.t("hub_server_url")
            subtitle: Api.t(Hub.isPublic ? "hub_public_title" : "hub_server_url_description")
            setting: "hubUrl"
            TextInputField {
                id: address
                Layout.preferredWidth: Theme.font.normal * 16
                Layout.fillWidth: true
                text: pane.hubAddress
                placeholder: Api.t("hub_server_url")
            }
            TextButton {
                text: Api.t("save")
                disabled: !address.text.trim() || address.text.trim() === Store.config.hubUrl || pane.working
                onClicked: {
                    Store.setConfig("hubUrl",address.text.trim())
                    address.text = Qt.binding(() => pane.hubAddress)
                }
            }
        }
        ColumnLayout {
            visible: !!Hub.status && !Hub.signedIn
            Layout.fillWidth: true
            Layout.margins: Theme.spacing.larger
            spacing: Theme.spacing.normal
            TextInputField {
                id: email
                objectName: "hubEmail"
                Layout.fillWidth: true
                enabled: !pane.working
                placeholder: Api.t("hub_email")
            }
            TextInputField {
                id: display
                Layout.fillWidth: true
                visible: pane.creating
                enabled: !pane.working
                placeholder: Api.t("hub_display_name")
            }
            RowLayout {
                Layout.fillWidth: true
                TextInputField {
                    id: secret
                    objectName: "hubPassword"
                    Layout.fillWidth: true
                    placeholder: Api.t("password")
                    enabled: !pane.working
                    secret: !pane.revealPassword
                    onAccepted: pane.submit()
                }
                TextButton {
                    objectName: "hubReveal"
                    text: Api.t(pane.revealPassword ? "hide_section" : "show_section")
                    Accessible.description: Api.t("password")
                    kind: "text"
                    disabled: pane.working
                    onClicked: pane.revealPassword = !pane.revealPassword
                }
            }
            AppText {
                Layout.fillWidth: true
                visible: !!pane.error
                text: pane.error
                color: Theme.error
                wrapMode: Text.Wrap
            }
            GridLayout {
                Layout.fillWidth: true
                columns: width < Theme.minimumPageWidth ? 1 : 2
                RowLayout {
                    Layout.fillWidth: true
                    TextButton {
                        kind: "text"
                        text: Api.t(pane.creating ? "hub_switch_to_login" : "hub_switch_to_register")
                        disabled: pane.working
                        onClicked: {
                            pane.error = ""
                            pane.creating = !pane.creating
                        }
                    }
                    Item { Layout.fillWidth: true }
                }
                TextButton {
                    objectName: "hubSubmit"
                    Layout.alignment: Qt.AlignRight
                    text: Api.t(pane.working ? "hub_signing_in" : pane.creating ? "hub_create_account" : "hub_sign_in")
                    disabled: pane.working || !email.text.trim() || !secret.text
                    onClicked: pane.submit()
                }
            }
            Flow {
                objectName: "hubProviders"
                visible: !Hub.isPublic
                Layout.fillWidth: true
                Layout.preferredHeight: implicitHeight
                spacing: Theme.spacing.small
                Repeater {
                    model: pane.providers
                    delegate: TextButton {
                        required property var modelData
                        kind: "outlined"
                        text: Api.t("hub_continue_with",{provider:modelData.label})
                        disabled: pane.working
                        onClicked: pane.auth("HubOauthLogin",{provider:modelData.id})
                    }
                }
            }
        }
        SettingRow {
            visible: Hub.signedIn
            readonly property var user: Hub.status?.user || {}
            title: user.displayName || user.email || ""
            subtitle: user.displayName ? user.email || "" : ""
            TextButton {
                kind: "outlined"
                icon: "logout"
                text: Api.t("hub_sign_out")
                onClicked: {
                    pane.hideRecovery()
                    Api.call("HubLogout", {}, () => Hub.load())
                }
            }
        }
        SettingRow {
            objectName: "hubIdentities"
            visible: Hub.signedIn && !Hub.isPublic && !!pane.linked
            title: Api.t("hub_linked_accounts")
            subtitle: pane.linked
        }
    }
    SettingsCard {
        footer: pane.sync?.lastError || ""
        SettingRow {
            title: Api.t("hub_sync_enabled")
            setting: "hubSyncEnabled"
            subtitle: pane.syncSummary
            Switch {
                label: Api.t("hub_sync_enabled")
                checked: !!Store.config.hubSyncEnabled
                onToggled: value => Store.setConfig("hubSyncEnabled",value)
            }
            TextButton {
                visible: Hub.signedIn
                kind: "tonal"
                icon: "sync"
                text: Api.t("hub_sync_now")
                disabled: !Store.config.hubSyncEnabled || !pane.key?.present || !!pane.sync?.syncing
                onClicked: pane.readSync(true)
            }
        }
        SettingSwitch { title: Api.t("hub_remote_control_enabled"); setting: Hub.remoteSetting }
    }

    SettingsCard {
        visible: Hub.signedIn
        title: Api.t("hub_key_title")
        Loading { visible: !pane.key && !pane.keyError; Layout.alignment: Qt.AlignHCenter }
        SettingRow {
            visible: !!pane.keyError
            title: Api.t("settings_read_failed")
            subtitle: pane.keyError
            TextButton { text: Api.t("update_retry"); onClicked: pane.loadAccount() }
        }
        footer: pane.key?.present ? "" : Api.t(Hub.isPublic ? "hub_public_key_missing" : "hub_key_missing")
        SettingRow {
            visible: !!pane.key?.present
            title: Api.t("hub_key_fingerprint",{fingerprint:pane.key?.fingerprint || ""})
            TextButton {
                objectName: "hubReplaceKey"
                kind: "text"
                text: Api.t(pane.replacingKey ? "cancel" : "hub_key_import")
                onClicked: {
                    pane.replacingKey = !pane.replacingKey
                    if (!pane.replacingKey) code.text = ""
                }
            }
            TextButton {
                objectName: "hubRecovery"
                kind: "tonal"
                text: Api.t(pane.recovery ? "hub_key_hide" : "hub_key_show")
                disabled: pane.exporting
                onClicked: pane.recovery ? pane.hideRecovery() : pane.showRecovery()
            }
        }
        ColumnLayout {
            visible: !!pane.recovery
            Layout.fillWidth: true
            Layout.margins: Theme.spacing.larger
            AppText {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                color: Theme.m3onSurfaceVariant
                text: Api.t("hub_key_code_hint")
            }
            RowLayout {
                Layout.fillWidth: true
                AppText {
                    Layout.fillWidth: true
                    wrapMode: Text.WrapAnywhere
                    color: Theme.m3onSurface
                    text: pane.recovery
                    textFormat: Text.PlainText
                }
                TextButton {
                    text: Api.t("hub_key_copy")
                    onClicked: Nav.copy(pane.recovery,Api.t("hub_key_copied"))
                }
            }
        }
        SettingRow {
            visible: !!pane.key && !pane.key.present
            title: Api.t("hub_key_needed")
            TextButton {
                text: Api.t("hub_key_create")
                onClicked: Api.call("CreateHubAccountKey",{},reply => {
                    if (!pane) return
                    pane.key = reply
                    pane.readSync(false)
                })
            }
        }
        SettingRow {
            visible: !!pane.key && (!pane.key.present || pane.replacingKey)
            title: Api.t("hub_key_import")
            TextInputField {
                id: code
                Layout.fillWidth: true
                Layout.preferredWidth: Theme.font.normal * 15
                placeholder: Api.t("hub_key_code_placeholder")
                secret: true
            }
            TextButton {
                text: Api.t("import")
                disabled: !code.text.trim()
                onClicked: Api.call("ImportHubAccountKey",{recoveryCode:code.text.trim(),replace:!!pane.key?.present},reply => {
                    if (!pane) return
                    code.text = ""
                    pane.replacingKey = false
                    pane.hideRecovery()
                    pane.key = reply
                    pane.readSync(false)
                })
            }
        }
    }
    SettingsCard {
        visible: Hub.signedIn
        title: Api.t("hub_devices")
        SettingRow { visible: !pane.devices.length; title: Api.t("hub_no_devices") }
        Repeater {
            model: pane.devices
            delegate: SettingRow {
                id: device
                required property var modelData
                title: modelData.name
                subtitle: [modelData.platform, modelData.isCurrent ? Api.t("hub_this_device")
                    : modelData.lastSeenAtUnix > 0 ? Api.timestamp(modelData.lastSeenAtUnix) : ""].filter(Boolean).join(" · ")
                TextButton {
                    kind: "text"
                    text: Api.t("hub_revoke_device")
                    onClicked: pane.remove(device.modelData,true)
                }
            }
        }
    }
    SettingsCard {
        objectName: "hubPasskeys"
        visible: Hub.signedIn && !Hub.isPublic
        title: Api.t("hub_passkeys")
        SettingRow { visible: !pane.passkeys.length; title: Api.t("hub_no_passkeys") }
        Repeater {
            model: pane.passkeys
            delegate: SettingRow {
                id: passkey
                required property var modelData
                title: modelData.name
                subtitle: Api.timestamp(modelData.lastUsedAtUnix || modelData.createdAtUnix)
                TextButton {
                    kind: "text"
                    icon: "delete"
                    text: Api.t("delete")
                    onClicked: pane.remove(passkey.modelData,false)
                }
            }
        }
    }
    JamCard { objectName:"hubJam"; visible: Hub.signedIn && !Hub.isPublic }
}
