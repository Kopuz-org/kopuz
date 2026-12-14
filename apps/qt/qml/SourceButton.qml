import QtQuick
import QtQuick.Layouts

Item {
    id: button
    property bool compact: false
    property bool railOnly: false
    implicitHeight: railOnly ? 44 : compact ? 32 : 58
    implicitWidth: railOnly ? 44 : compact ? line.implicitWidth + 20 : 200

    readonly property var active: Store.activeSource
    readonly property var service: active && active.service ? active.service : null
    readonly property string stateName: active && active.state ? active.state : ""
    readonly property color stateColor: {
        if (stateName === "SOURCE_STATE_ONLINE") return Theme.success
        if (stateName === "SOURCE_STATE_CHECKING") return "#e6c84f"
        if (stateName === "SOURCE_STATE_AUTH_EXPIRED") return "#f0a050"
        if (stateName === "SOURCE_STATE_OFFLINE") return Theme.error
        return Theme.outline
    }

    Rectangle {
        id: card
        anchors.fill: parent
        radius: button.compact ? Theme.rounding.small : area.pressed ? Theme.rounding.normal : Theme.rounding.large
        color: menu.visible ? Theme.surfaceContainerHighest
            : Theme.material && !button.compact ? Theme.surfaceContainerHigh : "transparent"
        Behavior on radius { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }

        StateLayer {
            id: area
            radius: card.radius
            label: button.active ? button.active.name : qsTr("No source")
            onActivated: menu.visible ? menu.close() : menu.open()
        }
    }

    ServiceIcon {
        visible: button.railOnly
        anchors.centerIn: parent
        source: button.service ? button.service.icon : null
        size: 22
        color: button.service && button.service.accent ? button.service.accent : Theme.primary
    }

    RowLayout {
        id: line
        visible: button.compact
        anchors.centerIn: parent
        spacing: 8
        ServiceIcon {
            source: button.service ? button.service.icon : null
            color: button.service && button.service.accent ? button.service.accent : Theme.primary
            size: 16
        }
        AppText {
            Layout.maximumWidth: 160
            text: button.active ? button.active.name : qsTr("No source")
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.normal
            font.weight: Font.DemiBold
            elide: Text.ElideRight
        }
        Rectangle {
            implicitWidth: 7
            implicitHeight: 7
            radius: 3.5
            color: button.stateColor
        }
        Icon {
            name: "expand_more"
            size: 14
            color: Theme.m3onSurfaceVariant
        }
    }

    RowLayout {
        visible: !button.compact && !button.railOnly
        anchors.fill: parent
        anchors.leftMargin: 10
        anchors.rightMargin: 10
        spacing: 8

        Rectangle {
            Layout.preferredWidth: 34
            Layout.preferredHeight: 34
            radius: Theme.rounding.small
            color: Theme.surfaceContainerHighest
            ServiceIcon {
                anchors.centerIn: parent
                source: button.service ? button.service.icon : null
                color: button.service && button.service.accent ? button.service.accent : Theme.m3onSurface
                size: 22
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            spacing: 1
            AppText {
                Layout.fillWidth: true
                text: button.active ? button.active.name : qsTr("No source")
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.normal
                font.weight: Font.DemiBold
                elide: Text.ElideRight
            }
            RowLayout {
                Layout.fillWidth: true
                spacing: 6
                Rectangle {
                    visible: button.stateName !== "" && button.stateName !== "SOURCE_STATE_ONLINE"
                    implicitWidth: 6
                    implicitHeight: 6
                    radius: 3
                    color: button.stateColor
                }
                AppText {
                    Layout.fillWidth: true
                    text: button.stateName === "SOURCE_STATE_OFFLINE" ? Api.t("offline_mark")
                        : button.stateName === "SOURCE_STATE_AUTH_EXPIRED" ? Api.t("playback_sign_in_again")
                        : button.stateName === "SOURCE_STATE_CHECKING" ? qsTr("Connecting")
                        : button.service ? Api.text(button.service.name) : ""
                    color: Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.smaller
                    elide: Text.ElideRight
                }
            }
        }

        Icon {
            name: "expand_more"
            size: 18
            color: Theme.m3onSurfaceVariant
        }
    }

    Menu {
        id: menu
        x: button.compact ? button.width - width : 0
        y: button.height + 6
        width: Math.max(button.width, 240)
        entries: Store.sources.map(item => ({ label: item.name, checked: item.active, action: () => Store.selectSource(item.id) }))
    }
}
