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
                    required property int index
                    readonly property bool isFirst: index === 0
                    readonly property bool isLast: index === section.modelData.services.length - 1
                    property alias hit: action
                    Layout.fillWidth: true
                    implicitHeight: row.implicitHeight + Theme.spacing.larger * 2

                    Rectangle {
                        id: surface
                        anchors.fill: parent
                        readonly property real outer: Theme.corner(20)
                        readonly property real inner: Theme.corner(4)
                        readonly property real pressedRadius: Theme.corner(12)
                        radius: Theme.material ? inner : Theme.rounding.large
                        topLeftRadius: !Theme.material ? radius : action.pressed ? pressedRadius : card.isFirst ? outer : inner
                        topRightRadius: topLeftRadius
                        bottomLeftRadius: !Theme.material ? radius : action.pressed ? pressedRadius : card.isLast ? outer : inner
                        bottomRightRadius: bottomLeftRadius
                        color: Theme.material ? Theme.surfaceContainer : "transparent"

                        Behavior on topLeftRadius {
                            NumberAnimation {
                                duration: Theme.anim.fastSpatial
                                easing.type: Easing.BezierSpline
                                easing.bezierCurve: Theme.curve.fastSpatial
                            }
                        }
                        Behavior on bottomLeftRadius {
                            NumberAnimation {
                                duration: Theme.anim.fastSpatial
                                easing.type: Easing.BezierSpline
                                easing.bezierCurve: Theme.curve.fastSpatial
                            }
                        }

                        StateLayer {
                            id: action
                            objectName: "service." + card.modelData.id
                            radius: surface.radius
                            label: Api.text(card.modelData.name)
                            Accessible.description: Api.text(card.modelData.summary)
                            onActivated: picker.chosen(card.modelData)
                        }
                    }

                    RowLayout {
                        id: row
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.margins: Theme.spacing.larger
                        spacing: Theme.spacing.larger
                        Rectangle {
                            Layout.preferredWidth: Theme.material ? 42 : Theme.navIcon
                            Layout.preferredHeight: Layout.preferredWidth
                            radius: Theme.material ? width / 2 : 0
                            color: Theme.material ? Theme.surfaceContainerHigh : "transparent"
                            ServiceIcon {
                                anchors.centerIn: parent
                                source: card.modelData.icon
                                color: card.modelData.accent || Theme.primaryText
                                size: Theme.navIcon
                            }
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: Theme.unit
                            AppText {
                                Layout.fillWidth: true
                                text: Api.text(card.modelData.name)
                                color: Theme.m3onSurface
                                font.weight: Theme.weighted(Font.DemiBold, Theme.font.normal)
                                elide: Text.ElideRight
                            }
                            AppText {
                                Layout.fillWidth: true
                                text: Api.text(card.modelData.summary)
                                color: Theme.m3onSurfaceVariant
                                wrapMode: Text.Wrap
                            }
                        }
                        Rectangle {
                            visible: !!badgeText.text
                            implicitWidth: badgeText.implicitWidth + (Theme.material ? 16 : 0)
                            implicitHeight: Theme.material ? Math.max(24, badgeText.implicitHeight + 8) : badgeText.implicitHeight
                            radius: Theme.material ? height / 2 : 0
                            color: Theme.material ? Theme.secondaryContainer : "transparent"
                            AppText {
                                id: badgeText
                                anchors.centerIn: parent
                                text: [card.modelData.sponsored ? Api.t("sponsored") : "",
                                    card.modelData.experimental ? Api.t("experimental") : ""].filter(Boolean).join(" · ")
                                color: Theme.material ? Theme.m3onSecondaryContainer : Theme.primaryText
                                font.pixelSize: Theme.font.smaller
                                font.weight: Theme.material ? Font.Medium : Font.Normal
                            }
                        }
                        Icon { name:"chevron_right"; color:Theme.m3onSurfaceVariant; size:Theme.navIcon }
                    }
                }
            }
        }
    }
}
