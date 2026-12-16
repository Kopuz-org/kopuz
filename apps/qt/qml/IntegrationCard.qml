import QtQuick
import QtQuick.Layouts

SettingsCard {
    id: card
    property var integration: ({})
    property var answers: Api.formAnswers(integration.fields)
    property var profiles: []
    readonly property bool dirty: !Api.sameAnswers(answers, Api.formAnswers(integration.fields))
    signal changed

    onIntegrationChanged: answers = Api.formAnswers(integration.fields)

    function run(name, request) {
        Api.call(name, request, () => card.changed(), () => card.changed())
    }

    Component.onCompleted: {
        if (integration.connect === "CONNECT_KIND_BROWSER_PROFILE")
            Api.call("GetBrowserProfiles", {}, reply => card.profiles = reply.profiles || [], () => {})
    }

    RowLayout {
        Layout.fillWidth: true
        Layout.margins: 16
        Layout.leftMargin: 20
        spacing: 14
        Rectangle {
            Layout.preferredWidth: 44
            Layout.preferredHeight: 44
            radius: 14
            color: card.integration.configured ? Theme.primaryContainer : Theme.surfaceContainerHighest
            ServiceIcon {
                anchors.centerIn: parent
                source: card.integration.icon
                color: card.integration.configured ? Theme.m3onPrimaryContainer : Theme.m3onSurfaceVariant
                size: 22
            }
        }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 2
            AppText {
                Layout.fillWidth: true
                text: Api.text(card.integration.name)
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.larger
                font.weight: Font.DemiBold
            }
            AppText {
                Layout.fillWidth: true
                text: card.integration.configured ? qsTr("Connected") : qsTr("Not connected")
                color: card.integration.configured ? Theme.primaryText : Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.smaller
            }
        }
        TextButton {
            visible: !!card.integration.configured && card.integration.connect !== "CONNECT_KIND_NONE"
            kind: "outlined"
            text: qsTr("Disconnect")
            onClicked: card.run("ClearIntegration", { id: card.integration.id })
        }
        TextButton {
            visible: card.integration.connect === "CONNECT_KIND_WEB_SIGN_IN"
            kind: card.integration.configured ? "tonal" : "filled"
            text: card.integration.configured ? Api.t("reconnect") : Api.t("first_run_step_connect")
            onClicked: card.run("AuthenticateIntegration", { id: card.integration.id })
        }
        TextButton {
            id: fromBrowser
            visible: card.integration.connect === "CONNECT_KIND_BROWSER_PROFILE"
            kind: card.integration.configured ? "tonal" : "filled"
            text: card.integration.configured ? Api.t("reconnect") : Api.t("first_run_step_connect")
            disabled: card.profiles.length === 0
            onClicked: Nav.menu(card.profiles.map(profile => ({
                label: profile.browser + ": " + profile.name,
                action: () => card.run("ConnectIntegrationFromBrowser", { id: card.integration.id, profile: profile.id })
            })), fromBrowser, 0, fromBrowser.height + 4)
        }
    }

    Repeater {
        model: (card.integration.fields || []).filter(field => Api.formVisible(field, card.answers))
        delegate: SchemaField {
            required property var modelData
            field: modelData
            value: card.answers[modelData.key] || ""
            onChanged: value => {
                const next = Object.assign({}, card.answers)
                next[modelData.key] = value
                card.answers = next
            }
        }
    }

    RowLayout {
        Layout.alignment: Qt.AlignRight
        Layout.margins: 12
        visible: card.dirty
        TextButton {
            text: Api.t("save")
            onClicked: card.run("SetIntegrationSettings", {
                id: card.integration.id,
                values: Api.formValues(card.integration.fields, card.answers, false).concat(Api.formValues(card.integration.fields, card.answers, true))
            })
        }
    }
}
