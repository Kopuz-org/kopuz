pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic as Controls

Dialog {
    id: login
    closePolicy: busy ? Controls.Popup.NoAutoClose : Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutside
    property var source: null
    property var profiles: []
    property string error: ""
    property bool submitted: false
    property bool busy: false
    readonly property bool choosing: profiles.length > 0
    readonly property bool missingUser: submitted && !user.text.trim()
    readonly property bool missingPassword: submitted && !secret.text
    title: choosing ? Api.t("browser_sessions_heading") : Api.t("login_to_service", {service: source?.name || ""})
    onClosed: {
        user.text = secret.text = error = ""
        submitted = busy = false
        source = null
        profiles = []
    }
    Connections {
        target: Store
        function onPasswordRequested(source) {
            login.source = source
            login.open()
        }
        function onProfileRequested(source, sessions) {
            login.source = source
            login.profiles = sessions
            login.open()
        }
    }
    onOpened: if (!choosing) user.focusInput()

    function submit() {
        if (busy || !source || choosing) return
        submitted = true
        error = ""
        if (missingUser || missingPassword) {
            (missingUser ? user : secret).focusInput()
            return
        }
        busy = true
        Api.call("LoginSource", {serverId:source.id, username:user.text.trim(), password:secret.text},
            acceptedLogin, refused)
    }
    function acceptedLogin() {
        Store.loadSources()
        close()
    }
    function refused(failure) {
        busy = false
        error = failure.message
    }

    AppText {
        Layout.fillWidth: true
        visible: login.choosing
        text: Api.t("browser_session_help")
        wrapMode: Text.Wrap
        color: Theme.m3onSurfaceVariant
    }
    Repeater {
        model: login.profiles
        delegate: SettingRow {
            id: row
            required property var modelData
            title: Api.t("browser_session_name", { browser:modelData.browser, profile:modelData.profile })
            subtitle: modelData.account || ""
            TextButton {
                text: Api.t("browser_session_use")
                kind: "tonal"
                disabled: login.busy
                onClicked: {
                    login.busy = true
                    Api.call("ImportBrowserSession", {id:login.source.id, session:row.modelData.id}, () => {
                        Store.raise(Api.t("signed_in"))
                        login.acceptedLogin()
                    }, login.refused)
                }
            }
        }
    }
    TextInputField {
        id: user
        objectName: "loginUser"
        Layout.fillWidth: true
        visible: !login.choosing
        enabled: !login.busy
        placeholder: Api.t("username")
        onAccepted: secret.focusInput()
    }
    AppText {
        visible: login.missingUser
        Layout.fillWidth: true
        text: Api.t("username_required")
        color: Theme.error
        Accessible.role: Accessible.AlertMessage
    }
    TextInputField {
        id: secret
        objectName: "loginPassword"
        Layout.fillWidth: true
        visible: !login.choosing
        enabled: !login.busy
        placeholder: Api.t("password")
        secret: true
        onAccepted: login.submit()
    }
    AppText {
        visible: login.missingPassword
        Layout.fillWidth: true
        text: Api.t("password_required")
        color: Theme.error
        Accessible.role: Accessible.AlertMessage
    }
    AppText {
        Layout.fillWidth: true
        visible: !!login.error
        text: login.error
        color: Theme.error
        wrapMode: Text.Wrap
        Accessible.role: Accessible.AlertMessage
    }
    actions: [
        TextButton { kind: "text"; text: Api.t("cancel"); disabled: login.busy; onClicked: login.close() },
        TextButton {
            objectName: "loginSubmit"
            disabled: login.busy
            text: Api.t(login.busy ? "logging_in" : login.choosing ? "sign_in_with_browser" : "login")
            onClicked: {
                if (!login.choosing) {
                    login.submit()
                    return
                }
                Store.browserSignIn(login.source.id)
                login.close()
            }
        }
    ]
}
