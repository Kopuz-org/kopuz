import QtQuick
import QtQuick.Layouts

Item {
    id: button
    property bool compact: false
    property bool railOnly: false
    implicitHeight: railOnly ? 44 : compact ? (Theme.material ? 36 : 32) : 58
    implicitWidth: railOnly ? 44 : compact ? line.implicitWidth + (Theme.material ? 24 : 20) : 200

    readonly property var active: Store.activeSource
    readonly property var service: active?.service ?? null
    readonly property string stateName: Store.switchingTo ? "SOURCE_STATE_CHECKING" : active?.state || ""
    readonly property color stateColor: stateName === "SOURCE_STATE_CHECKING" ? Theme.warning
        : ["SOURCE_STATE_AUTH_EXPIRED", "SOURCE_STATE_OFFLINE"].includes(stateName) ? Theme.error : Theme.success
    readonly property bool tonalOpen: Theme.material && menu.visible

    component Dot: Rectangle {
        id: dot
        implicitWidth: Theme.spacing.smaller
        implicitHeight: implicitWidth
        radius: width / 2
        color: button.stateColor
        SequentialAnimation on opacity {
            running: button.visible && button.stateName === "SOURCE_STATE_CHECKING" && Theme.spatial
            loops: Animation.Infinite
            onRunningChanged: if (!running) dot.opacity = 1
            NumberAnimation { to: 0.3; duration: Theme.anim.extraLarge * 2 }
            NumberAnimation { to: 1; duration: Theme.anim.extraLarge * 2 }
        }
    }

    Rectangle {
        id: card
        anchors.fill: parent
        radius: !Theme.material
            ? (button.compact ? Theme.rounding.small : area.pressed ? Theme.rounding.normal : Theme.rounding.large)
            : button.railOnly ? (area.pressed ? Theme.corner(12) : height / 2)
            : button.compact ? (area.pressed ? Theme.corner(8) : height / 2)
            : area.pressed ? Theme.corner(12) : Theme.corner(20)
        color: Theme.material
            ? (menu.visible ? Theme.secondaryContainer : Theme.surfaceContainerHigh)
            : (menu.visible ? Theme.surfaceContainerHighest : "transparent")
        Behavior on radius { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
        Behavior on color { ColorAnimation { duration: Theme.anim.effects; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.effects } }

        StateLayer {
            id: area
            radius: card.radius
            color: button.tonalOpen ? Theme.m3onSecondaryContainer : Theme.m3onSurface
            label: button.active ? button.active.name : Api.t("mac_no_source")
            onActivated: menu.visible ? menu.close() : menu.show(button)
            Tooltip { text: area.label; shown: button.railOnly && (area.containsMouse || area.activeFocus) }
        }
    }

    ServiceIcon {
        visible: button.railOnly
        anchors.centerIn: parent
        source: button.service?.icon ?? null
        size: 22
        color: button.tonalOpen ? Theme.m3onSecondaryContainer : (button.service?.accent || Theme.primaryIndicator)
    }

    Dot {
        visible: button.railOnly
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: Theme.spacing.small
    }
    RowLayout {
        id: line
        visible: button.compact
        anchors.centerIn: parent
        spacing: 8
        ServiceIcon {
            source: button.service?.icon ?? null
            color: button.tonalOpen ? Theme.m3onSecondaryContainer : (button.service?.accent || Theme.primaryIndicator)
            size: 16
        }
        AppText {
            Layout.maximumWidth: 160
            text: area.label
            color: button.tonalOpen ? Theme.m3onSecondaryContainer : Theme.m3onSurface
            font.pixelSize: Theme.font.normal
            font.weight: Theme.weighted(Font.DemiBold, Theme.font.normal)
            elide: Text.ElideRight
        }
        Dot {}
        Icon {
            name: "expand_more"
            size: 14
            color: button.tonalOpen ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
            rotation: Theme.material && menu.visible ? 180 : 0
            Behavior on rotation {
                NumberAnimation {
                    duration: Theme.anim.fastSpatial
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.curve.fastSpatial
                }
            }
        }
    }

    RowLayout {
        visible: !button.compact && !button.railOnly
        anchors.fill: parent
        anchors.leftMargin: 10
        anchors.rightMargin: 10
        spacing: 10

        Rectangle {
            Layout.preferredWidth: 36
            Layout.preferredHeight: 36
            radius: Theme.material ? width / 2 : Theme.rounding.small
            color: button.tonalOpen ? Theme.primaryContainer : Theme.surfaceContainerHighest
            ServiceIcon {
                anchors.centerIn: parent
                source: button.service?.icon ?? null
                color: button.tonalOpen ? Theme.m3onPrimaryContainer : (button.service?.accent || Theme.m3onSurface)
                size: 22
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            spacing: 1
            AppText {
                Layout.fillWidth: true
                text: area.label
                color: button.tonalOpen ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                font.pixelSize: Theme.font.normal
                font.weight: Theme.weighted(Font.DemiBold, Theme.font.normal)
                elide: Text.ElideRight
            }
            RowLayout {
                Layout.fillWidth: true
                spacing: 6
                Dot {}
                AppText {
                    Layout.fillWidth: true
                    text: button.stateName === "SOURCE_STATE_OFFLINE" ? Api.t("offline_mark")
                        : button.stateName === "SOURCE_STATE_AUTH_EXPIRED" ? Api.t("playback_sign_in_again")
                        : button.stateName === "SOURCE_STATE_CHECKING" ? Api.t("mac_connecting")
                        : button.service ? Api.text(button.service.name) : ""
                    color: button.tonalOpen ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.smaller
                    elide: Text.ElideRight
                }
            }
        }

        Icon {
            name: "expand_more"
            size: 18
            color: button.tonalOpen ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
            rotation: Theme.material && menu.visible ? 180 : 0
            Behavior on rotation {
                NumberAnimation {
                    duration: Theme.anim.fastSpatial
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.curve.fastSpatial
                }
            }
        }
    }

    SourcePopup { id: menu }
}
