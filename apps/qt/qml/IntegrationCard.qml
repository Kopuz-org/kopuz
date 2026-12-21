import QtQuick
import QtQuick.Layouts

SettingsCard {
    id: card
    property var integration: ({})
    property var saved: Api.formAnswers(integration.fields)
    property var answers: saved
    property var profiles: []
    property bool saving: false
    readonly property string visibleKeys: JSON.stringify((integration.fields || [])
        .filter(field => Api.formVisible(field, answers)).map(field => field.key))
    function stage(key, value) {
        answers = Object.assign({}, answers, { [key]: value })
    }
    readonly property bool dirty: !Api.sameAnswers(answers, saved)
    signal changed

    onIntegrationChanged: {
        saved = Api.formAnswers(integration.fields)
        answers = saved
    }

    function run(name, request) {
        if (saving) return
        saving = true
        Api.call(name, request, reply => {
            if (!card) return
            card.saving = false
            card.saved = Api.formAnswers(reply.fields || card.integration.fields)
            card.answers = card.saved
            card.changed()
        }, error => {
            Store.raise(error.message, "NOTICE_LEVEL_ERROR")
            if (!card) return
            card.saving = false
            card.answers = card.saved
        })
    }

    Component.onCompleted: {
        if (integration.connect === "CONNECT_KIND_BROWSER_PROFILE")
            Api.retryRead("GetBrowserProfiles", {}, reply => card.profiles = reply.profiles || [])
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
                visible: !card.title
                Layout.fillWidth: true
                text: Api.text(card.integration.name)
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.larger
                font.weight: Font.DemiBold
            }
            AppText {
                Layout.fillWidth: true
                text: card.integration.configured ? Api.t("mac_connected") : Api.t("mac_not_connected")
                color: card.integration.configured ? Theme.primaryText : Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.smaller
            }
        }
        TextButton {
            visible: !!card.integration.configured && card.integration.connect !== "CONNECT_KIND_NONE"
            kind: "outlined"
            text: Api.t("integration_disconnect")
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
        model: JSON.parse(card.visibleKeys)
        delegate: SchemaField {
            required property var modelData
            enabled: !card.saving
            field: card.integration.fields.find(item => item.key === modelData) || ({})
            savedSecret: !!card.integration.configured || field.placeholder?.value === "secret_saved"
            value: card.answers[modelData] || ""
            onDrafted: value => card.stage(modelData, value)
            onChanged: value => card.stage(modelData, value)
        }
    }

    RowLayout {
        Layout.alignment: Qt.AlignRight
        Layout.margins: 12
        visible: card.dirty
        TextButton {
            text: Api.t("save")
            disabled: card.saving
            onClicked: card.run("SetIntegrationSettings", {
                id: card.integration.id,
                values: Api.formValues(card.integration.fields, card.answers, false).concat(Api.formValues(card.integration.fields, card.answers, true))
            })
        }
    }
}
