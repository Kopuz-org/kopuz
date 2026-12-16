import QtQuick
import QtQuick.Layouts

SettingsPane {
    id: pane
    property string selected: Store.activeSource ? Store.activeSource.id : ""
    readonly property var source: Store.sources.find(item => item.id === pane.selected) || null
    property var answers: ({})
    property var report: []
    property bool testing: false

    onSourceChanged: {
        if (source && !Api.sameAnswers(answers, Api.formAnswers(source.settings)) && !dirty)
            answers = Api.formAnswers(source.settings)
    }
    property var quota: null
    function loadQuota() {
        quota = null
        if (source && source.capabilities && source.capabilities.storageQuota)
            Api.call("GetStorageQuota", { id: source.id }, reply => pane.quota = reply, () => {})
    }
    Component.onCompleted: {
        loadQuota()
        loadAccounts()
    }
    property var accounts: []
    readonly property var activeAccount: accounts.find(item => item.active) || null
    function loadAccounts() {
        accounts = []
        if (source && source.capabilities && source.capabilities.accounts)
            Api.call("GetSourceAccounts", { id: source.id }, reply => pane.accounts = reply.accounts || [], () => {})
    }
    function switchAccount() {
        Nav.menu(accounts.map(item => ({
            label: item.name + (item.handle ? " · " + item.handle : ""),
            icon: "person",
            checked: item.active,
            action: () => Api.call("SwitchSourceAccount", item.id ? { id: pane.source.id, account: item.id } : { id: pane.source.id }, () => {
                Store.raise(qsTr("Switched to %1").arg(item.name))
                Store.loadSources()
                Store.reload()
                pane.loadAccounts()
            })
        })), accountSwitch, 0, accountSwitch.height + 4)
    }
    property bool validating: false
    function validate() {
        validating = true
        Api.call("ValidateSource", { id: source.id }, () => {
            pane.validating = false
            Store.loadSources()
        }, () => pane.validating = false)
    }
    onSelectedChanged: {
        loadQuota()
        loadAccounts()
        report = []
        answers = source ? Api.formAnswers(source.settings) : {}
    }
    readonly property bool dirty: !!source && !Api.sameAnswers(answers, Api.formAnswers(source.settings))

    function stateTitle(state) {
        switch (state) {
        case "SOURCE_STATE_ONLINE": return qsTr("Online")
        case "SOURCE_STATE_AUTH_EXPIRED": return qsTr("Signed out")
        case "SOURCE_STATE_OFFLINE": return Api.t("offline_mark")
        case "SOURCE_STATE_CHECKING": return qsTr("Checking")
        default: return ""
        }
    }

    function stateColor(state) {
        switch (state) {
        case "SOURCE_STATE_ONLINE": return Theme.success
        case "SOURCE_STATE_CHECKING": return "#e6c84f"
        case "SOURCE_STATE_AUTH_EXPIRED": return "#f0a050"
        case "SOURCE_STATE_OFFLINE": return Theme.error
        default: return Theme.outline
        }
    }

    function signIn() {
        const kind = source.state === "SOURCE_STATE_AUTH_EXPIRED" && source.reauth !== "SIGN_IN_KIND_UNSPECIFIED" ? source.reauth : source.signIn
        if (kind === "SIGN_IN_KIND_PASSWORD")
            password.open()
        else if (kind === "SIGN_IN_KIND_BROWSER")
            offerSessions(source)
        else
            browserSignIn(source.id)
    }

    function browserSignIn(id) {
        Store.raise(qsTr("Finish signing in in the browser window"))
        Api.call("AuthenticateSource", { id: id }, () => {
            Store.loadSources()
            Store.raise(Api.t("signed_in"))
        })
    }

    function offerSessions(source) {
        const id = source.id
        Api.call("GetBrowserSessions", { service: source.service ? source.service.id : "" }, reply => {
            const sessions = reply.sessions || []
            if (sessions.length === 0) {
                pane.browserSignIn(id)
                return
            }
            const entries = sessions.map(session => ({
                label: [session.browser, session.profile].filter(part => !!part).join(" · ") + (session.account ? " (" + session.account + ")" : ""),
                icon: "person",
                action: () => Api.call("ImportBrowserSession", { id: id, session: session.id }, () => {
                    Store.loadSources()
                    Store.raise(Api.t("signed_in"))
                })
            }))
            entries.push({ divider: true }, { label: qsTr("Sign In in a New Browser Window…"), icon: "open_new", action: () => pane.browserSignIn(id) })
            Nav.menu(entries, signInButton, 0, signInButton.height + 4)
        }, () => pane.browserSignIn(id))
    }

    function test() {
        testing = true
        Api.call("TestSourceConnection", { id: source.id }, reply => {
            pane.testing = false
            pane.report = (reply.checks || []).map(check => ({
                passed: check.outcome === "CHECK_OUTCOME_PASSED",
                failed: check.outcome === "CHECK_OUTCOME_FAILED",
                text: ({
                    CHECK_STEP_REACH: qsTr("Reach the server"),
                    CHECK_STEP_SESSION: qsTr("Session"),
                    CHECK_STEP_SIGNED_IN_PLAYBACK: qsTr("Playback when signed in"),
                    CHECK_STEP_ANONYMOUS_PLAYBACK: qsTr("Playback when signed out"),
                    CHECK_STEP_PLAYBACK_TOKEN: Api.t("connection_step_playback_token")
                }[check.step] || "") + (check.detail ? ": " + check.detail : "")
            }))
        }, () => pane.testing = false)
    }

    RowLayout {
        Layout.fillWidth: true
        AppText {
            Layout.fillWidth: true
            text: Api.t("sources")
            color: Theme.primary
            font.pixelSize: Theme.font.normal
            font.weight: Font.DemiBold
        }
        TextButton {
            kind: "tonal"
            icon: "add"
            text: Api.t("add_source")
            onClicked: adder.open()
        }
    }

    Flow {
        Layout.fillWidth: true
        Layout.topMargin: -16
        spacing: 10
        Repeater {
            model: Store.sources
            delegate: Rectangle {
                id: card
                required property var modelData
                readonly property bool chosen: pane.selected === modelData.id
                width: 228
                height: 84
                radius: chosen ? 20 : 16
                color: chosen ? Theme.secondaryContainer : Theme.surfaceContainerLow
                border.width: modelData.active ? 2 : 0
                border.color: Theme.primary
                Behavior on radius { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
                Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
                StateLayer {
                    radius: card.radius
                    label: card.modelData.name || ""
                    onActivated: pane.selected = card.modelData.id
                }
                RowLayout {
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 12
                    ServiceIcon {
                        source: card.modelData.service ? card.modelData.service.icon : null
                        color: card.modelData.service && card.modelData.service.accent ? card.modelData.service.accent : Theme.primary
                        size: 26
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        AppText {
                            Layout.fillWidth: true
                            text: card.modelData.name
                            color: card.chosen ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                            font.pixelSize: Theme.font.larger
                            font.weight: Font.DemiBold
                            elide: Text.ElideRight
                        }
                        RowLayout {
                            spacing: 6
                            Rectangle {
                                visible: !!card.modelData.state
                                Layout.preferredWidth: 8
                                Layout.preferredHeight: 8
                                radius: 4
                                color: pane.stateColor(card.modelData.state)
                            }
                            AppText {
                                Layout.fillWidth: true
                                text: card.modelData.active ? qsTr("Playing from here") : (pane.stateTitle(card.modelData.state) || Api.text(card.modelData.service.name))
                                color: card.chosen ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                                font.pixelSize: Theme.font.smaller
                                elide: Text.ElideRight
                            }
                        }
                    }
                }
            }
        }
    }

    SettingsCard {
        visible: !!pane.source
        title: pane.source ? pane.source.name : ""
        SettingRow {
            title: qsTr("Service")
            subtitle: pane.source && pane.source.service ? Api.text(pane.source.service.name) + (pane.source.detail ? "  ·  " + pane.source.detail : "") : ""
            TextButton {
                visible: !!pane.source && !pane.source.active
                text: qsTr("Use This Source")
                onClicked: Store.selectSource(pane.source.id)
            }
        }
        SettingRow {
            visible: !!pane.source?.capabilities?.uploads
            title: Api.t("upload_music")
            TextButton {
                text: Api.t("upload_choose_files")
                icon: "open_new"
                onClicked: Nav.uploadRequested(pane.source)
            }
        }
        SettingRow {
            title: qsTr("Status")
            subtitle: pane.source ? pane.stateTitle(pane.source.state) || qsTr("Unknown") : ""
            IconButton {
                icon: "refresh"
                size: 36
                tip: qsTr("Check again")
                disabled: pane.validating
                onClicked: pane.validate()
            }
            TextButton {
                kind: "outlined"
                text: pane.testing ? qsTr("Testing") : qsTr("Test Connection")
                disabled: pane.testing
                onClicked: pane.test()
            }
        }
        Repeater {
            model: pane.report
            delegate: RowLayout {
                required property var modelData
                Layout.leftMargin: 20
                Layout.rightMargin: 20
                Layout.bottomMargin: 6
                spacing: 8
                Icon {
                    name: modelData.passed ? "check" : modelData.failed ? "error" : "remove"
                    size: 16
                    color: modelData.passed ? Theme.success : modelData.failed ? Theme.error : Theme.m3onSurfaceVariant
                }
                AppText {
                    Layout.fillWidth: true
                    text: modelData.text
                    color: Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.smaller
                    wrapMode: Text.Wrap
                }
            }
        }
        SettingRow {
            id: account
            visible: !!pane.source && pane.source.signIn !== "SIGN_IN_KIND_NONE" && pane.source.signIn !== "SIGN_IN_KIND_UNSPECIFIED"
            readonly property bool signedIn: !!pane.source && pane.source.authenticated && pane.source.state !== "SOURCE_STATE_AUTH_EXPIRED"
            title: Api.t("source_account")
            subtitle: signedIn ? Api.t("signed_in") : qsTr("Not signed in")
            TextButton {
                visible: account.signedIn
                kind: "outlined"
                text: qsTr("Sign Out")
                onClicked: Api.call("ClearCredentials", { id: pane.source.id }, () => Store.loadSources())
            }
            TextButton {
                id: signInButton
                visible: !account.signedIn
                text: qsTr("Sign In")
                onClicked: pane.signIn()
            }
        }
        SettingRow {
            visible: pane.accounts.length > 1
            title: qsTr("Using account")
            subtitle: pane.activeAccount ? pane.activeAccount.name + (pane.activeAccount.handle ? " · " + pane.activeAccount.handle : "") : ""
            TextButton {
                id: accountSwitch
                kind: "outlined"
                text: qsTr("Switch Account")
                onClicked: pane.switchAccount()
            }
        }
        SettingRow {
            visible: !!pane.source && !pane.source.permanent
            title: qsTr("Remove this source")
            subtitle: qsTr("Its library goes with it. Music files and accounts on the service stay as they are.")
            TextButton {
                kind: "outlined"
                icon: "delete"
                text: Api.t("remove")
                onClicked: removeDialog.open()
            }
        }
    }

    SettingsCard {
        visible: !!pane.quota && pane.quota.quotaBytes > 0
        title: qsTr("Storage")
        SettingRow {
            title: pane.quota ? qsTr("%1 of %2 used").arg(Api.bytes(pane.quota.usedBytes)).arg(Api.bytes(pane.quota.quotaBytes)) : ""
            subtitle: pane.quota ? qsTr("%1 free").arg(Api.bytes(pane.quota.remainingBytes)) : ""
            LinearProgress {
                Layout.preferredWidth: 200
                value: pane.quota && pane.quota.quotaBytes ? pane.quota.usedBytes / pane.quota.quotaBytes : 0
            }
        }
    }

    SchemaForm {
        visible: !!pane.source && (pane.source.settings || []).length > 0
        fields: pane.source ? pane.source.settings || [] : []
        answers: pane.answers
        onAnswer: (key, value) => {
            const next = Object.assign({}, pane.answers)
            next[key] = value
            pane.answers = next
        }
    }

    RowLayout {
        Layout.alignment: Qt.AlignRight
        visible: pane.dirty
        spacing: 8
        TextButton {
            kind: "text"
            text: qsTr("Revert")
            onClicked: pane.answers = Api.formAnswers(pane.source.settings)
        }
        TextButton {
            text: Api.t("save")
            onClicked: Api.call("SetSourceSettings", {
                id: pane.source.id,
                values: Api.formValues(pane.source.settings, pane.answers, false).concat(Api.formValues(pane.source.settings, pane.answers, true))
            }, () => Store.loadSources())
        }
    }

    Dialog {
        id: password
        title: pane.source ? qsTr("Sign in to %1").arg(pane.source.name) : ""
        property string error
        onOpened: {
            error = ""
            user.text = ""
            secret.text = ""
            user.focusInput()
        }
        TextInputField {
            id: user
            Layout.fillWidth: true
            placeholder: Api.t("username")
        }
        TextInputField {
            id: secret
            Layout.fillWidth: true
            placeholder: Api.t("password")
            secret: true
            onAccepted: if (!login.disabled) login.clicked()
        }
        AppText {
            Layout.fillWidth: true
            visible: password.error.length > 0
            text: password.error
            color: Theme.error
            wrapMode: Text.Wrap
        }
        actions: [
            TextButton { kind: "text"; text: Api.t("cancel"); onClicked: password.close() },
            TextButton {
                id: login
                text: qsTr("Sign In")
                disabled: !user.text || !secret.text
                onClicked: Api.call("LoginSource", { serverId: pane.source.id, username: user.text, password: secret.text }, () => {
                    Store.loadSources()
                    password.close()
                }, error => password.error = error.message)
            }
        ]
    }

    Dialog {
        id: removeDialog
        icon: "delete"
        title: pane.source ? qsTr("Remove \"%1\"?").arg(pane.source.name) : ""
        AppText {
            Layout.fillWidth: true
            text: qsTr("Its library goes with it. Music files on disk and accounts on the service stay as they are.")
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.larger
            wrapMode: Text.Wrap
        }
        actions: [
            TextButton { kind: "text"; text: Api.t("cancel"); onClicked: removeDialog.close() },
            TextButton {
                text: Api.t("remove")
                onClicked: {
                    const id = pane.source.id
                    removeDialog.close()
                    Api.call("DeleteSource", { id: id }, () => {
                        Store.loadSources()
                        pane.selected = Store.activeSource ? Store.activeSource.id : ""
                    })
                }
            }
        ]
    }

    AddSourceDialog {
        id: adder
        onAdded: id => pane.selected = id
    }
}
