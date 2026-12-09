import QtQuick
import QtQuick.Layouts

/// Every source the daemon knows as a card, the active one marked. Choosing one shows its state,
/// sign in or out, a connection test and its own settings; new ones are added from the button.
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
    onSelectedChanged: {
        report = []
        answers = source ? Api.formAnswers(source.settings) : {}
    }
    readonly property bool dirty: !!source && !Api.sameAnswers(answers, Api.formAnswers(source.settings))

    function stateTitle(state) {
        switch (state) {
        case "SOURCE_STATE_ONLINE": return qsTr("Online")
        case "SOURCE_STATE_AUTH_EXPIRED": return qsTr("Signed out")
        case "SOURCE_STATE_OFFLINE": return qsTr("Offline")
        case "SOURCE_STATE_CHECKING": return qsTr("Checking")
        default: return ""
        }
    }

    function stateColor(state) {
        switch (state) {
        case "SOURCE_STATE_ONLINE": return "#7fd37f"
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
        else
            Api.call("AuthenticateSource", { id: source.id }, () => Store.loadSources())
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
                    CHECK_STEP_PLAYBACK_TOKEN: qsTr("Playback token")
                }[check.step] || "") + (check.detail ? ": " + check.detail : "")
            }))
        }, () => pane.testing = false)
    }

    RowLayout {
        Layout.fillWidth: true
        Text {
            Layout.fillWidth: true
            text: qsTr("Sources")
            color: Theme.primary
            font.pixelSize: Theme.font.normal
            font.weight: Font.DemiBold
        }
        TextButton {
            kind: "tonal"
            icon: "add"
            text: qsTr("Add Source")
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
                    onClicked: pane.selected = card.modelData.id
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
                        Text {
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
                                width: 8
                                height: 8
                                radius: 4
                                color: pane.stateColor(card.modelData.state)
                            }
                            Text {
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
            title: qsTr("Status")
            subtitle: pane.source ? pane.stateTitle(pane.source.state) || qsTr("Unknown") : ""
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
                    color: modelData.passed ? "#7fd37f" : modelData.failed ? Theme.error : Theme.m3onSurfaceVariant
                }
                Text {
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
            title: qsTr("Account")
            subtitle: signedIn ? qsTr("Signed in") : qsTr("Not signed in")
            TextButton {
                visible: account.signedIn
                kind: "outlined"
                text: qsTr("Sign Out")
                onClicked: Api.call("ClearCredentials", { id: pane.source.id }, () => Store.loadSources())
            }
            TextButton {
                visible: !account.signedIn
                text: qsTr("Sign In")
                onClicked: pane.signIn()
            }
        }
        SettingRow {
            visible: !!pane.source && !pane.source.permanent
            title: qsTr("Remove this source")
            subtitle: qsTr("Its library goes with it. Music files and accounts on the service stay as they are.")
            TextButton {
                kind: "outlined"
                icon: "delete"
                text: qsTr("Remove")
                onClicked: removeDialog.open()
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
            text: qsTr("Save")
            onClicked: Api.call("SetSourceSettings", { id: pane.source.id, values: Api.formValues(pane.source.settings, pane.answers, false) }, () => Store.loadSources())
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
            placeholder: qsTr("Username")
        }
        TextInputField {
            id: secret
            Layout.fillWidth: true
            placeholder: qsTr("Password")
            secret: true
            onCommitted: if (text) login.clicked()
        }
        Text {
            Layout.fillWidth: true
            visible: password.error.length > 0
            text: password.error
            color: Theme.error
            wrapMode: Text.Wrap
        }
        actions: [
            TextButton { kind: "text"; text: qsTr("Cancel"); onClicked: password.close() },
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
        Text {
            Layout.fillWidth: true
            text: qsTr("Its library goes with it. Music files on disk and accounts on the service stay as they are.")
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.larger
            wrapMode: Text.Wrap
        }
        actions: [
            TextButton { kind: "text"; text: qsTr("Cancel"); onClicked: removeDialog.close() },
            TextButton {
                text: qsTr("Remove")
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
