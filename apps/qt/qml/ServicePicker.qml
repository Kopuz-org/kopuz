pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: picker
    required property var services
    required property bool reading
    required property string failure
    signal retry()
    signal chosen(var service)
    Layout.fillWidth: true
    spacing: Theme.spacing.large

    function group(service) {
        const tags = (service.fields || []).map(field => field.kind?.tag)
        if (tags.includes("FIELD_KIND_TAG_DIRECTORIES")) return "local"
        return tags.includes("FIELD_KIND_TAG_URL") ? "server" : "streaming"
    }
    readonly property var groups: [
        {key:"local", title:Api.t("onboarding_group_local"), hint:""},
        {key:"server", title:Api.t("first_run_server"), hint:Api.t("first_run_server_hint")},
        {key:"streaming", title:Api.t("first_run_streaming"), hint:Api.t("first_run_streaming_hint")}
    ].map(row => Object.assign({},row,{services:services.filter(service => group(service) === row.key)}))
        .filter(row => row.services.length)
    function focusFirst() {
        if (visible && !reading && !failure)
            sections.itemAt(0)?.focusFirst()
    }
    onVisibleChanged: if (visible) Qt.callLater(focusFirst)
    onGroupsChanged: Qt.callLater(focusFirst)

    Loading { Layout.alignment: Qt.AlignHCenter; visible: picker.reading }
    EmptyState {
        Layout.alignment: Qt.AlignHCenter
        visible: !picker.reading && (!!picker.failure || !picker.services.length)
        title: Api.t(picker.failure ? "first_run_services_failed" : "first_run_no_services")
        detail: picker.failure
        error: !!picker.failure
        actionLabel: Api.t("update_retry")
        onAction: picker.retry()
    }
    Repeater {
        id: sections
        model: picker.reading || picker.failure ? [] : picker.groups
        delegate: SettingsCard {
            id: section
            required property var modelData
            title: modelData.title
            footer: modelData.hint
            function focusFirst() { choices.itemAt(0)?.hit?.forceActiveFocus() }
            Repeater {
                id: choices
                model: section.modelData.services
                delegate: Item {
                    id: card
                    required property var modelData
                    property alias hit: action
                    Layout.fillWidth: true
                    implicitHeight: row.implicitHeight + Theme.spacing.larger * 2
                    StateLayer {
                        id: action
                        objectName: "service." + card.modelData.id
                        radius: Theme.rounding.large
                        label: Api.text(card.modelData.name)
                        Accessible.description: Api.text(card.modelData.summary)
                        onActivated: picker.chosen(card.modelData)
                    }
                    RowLayout {
                        id: row
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.margins: Theme.spacing.larger
                        spacing: Theme.spacing.larger
                        ServiceIcon {
                            source: card.modelData.icon
                            color: card.modelData.accent || Theme.primaryText
                            size: Theme.navIcon
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: Theme.unit
                            AppText {
                                Layout.fillWidth: true
                                text: Api.text(card.modelData.name)
                                color: Theme.m3onSurface
                                font.weight: Font.DemiBold
                                elide: Text.ElideRight
                            }
                            AppText {
                                Layout.fillWidth: true
                                text: Api.text(card.modelData.summary)
                                color: Theme.m3onSurfaceVariant
                                wrapMode: Text.Wrap
                            }
                        }
                        AppText {
                            visible: !!text
                            text: [card.modelData.sponsored ? Api.t("sponsored") : "",
                                card.modelData.experimental ? Api.t("experimental") : ""].filter(Boolean).join(" · ")
                            color: Theme.primaryText
                            font.pixelSize: Theme.font.smaller
                        }
                        Icon { name:"chevron_right"; color:Theme.m3onSurfaceVariant; size:Theme.navIcon }
                    }
                }
            }
        }
    }
}
