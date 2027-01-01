import QtQuick
import QtQuick.Layouts

Item {
    id: trigger
    property string label: Api.t("search")
    readonly property string binding: Commands.get("app.palette")?.keys[0] || ""
    property bool topStrip: false
    readonly property bool compact: width < (topStrip ? 180 : Theme.font.normal * 8)
    implicitHeight: Theme.material ? Math.max(Desktop.gnome || Desktop.mac ? 44 : 56, Theme.font.larger + Theme.spacing.extraLarge) : Theme.font.larger + Theme.spacing.larger
    implicitWidth: Theme.font.normal * 30
    Layout.minimumWidth: implicitHeight

    IconButton {
        anchors.centerIn: parent
        visible: trigger.compact
        kind: Theme.material ? "tonal" : "standard"
        icon: "search"
        size: Math.min(Theme.material ? 40 : Infinity, trigger.width > 0 ? trigger.width : trigger.implicitHeight, trigger.height > 0 ? trigger.height : trigger.implicitHeight)
        tip: Commands.tip("app.palette", trigger.label)
        onClicked: Nav.paletteRequested("")
    }

    Rectangle {
        anchors.fill: parent
        visible: !trigger.compact
        radius: Theme.material ? height / 2 : Theme.rounding.small
        color: Theme.material ? Theme.surfaceContainerHigh : Theme.surfaceContainerLow
        border.width: Theme.material ? 0 : 1
        border.color: Theme.outlineVariant

        Behavior on radius {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }
        Behavior on color {
            ColorAnimation {
                duration: Theme.anim.effects
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.effects
            }
        }

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: Theme.material ? 16 : Theme.spacing.normal
            anchors.rightMargin: Theme.material ? 12 : Theme.spacing.smaller
            spacing: Theme.spacing.small
            Icon { name: "search"; size: Theme.material ? 24 : Theme.font.larger; color: Theme.material ? Theme.m3onSurface : Theme.m3onSurfaceVariant }
            AppText {
                Layout.fillWidth: true
                text: trigger.label
                elide: Text.ElideRight
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.material ? Theme.font.larger : Theme.font.normal
            }
            Rectangle {
                visible: trigger.width > Theme.font.normal * 14 && !!trigger.binding
                implicitWidth: key.implicitWidth + Theme.spacing.normal
                implicitHeight: key.implicitHeight + Theme.spacing.small
                color: Theme.material ? Theme.secondaryContainer : Theme.surfaceContainerHighest
                radius: Theme.material ? height / 2 : Theme.rounding.small
                AppText {
                    color: Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                    id: key
                    anchors.centerIn: parent
                    text: Commands.keyLabel(trigger.binding)
                    font.pixelSize: Theme.font.smaller
                    font.weight: Theme.material ? Font.Medium : Font.Normal
                }
            }
        }
        StateLayer {
            id: area
            objectName: "quickSearch"
            label: trigger.label
            radius: parent.radius
            onActivated: Nav.paletteRequested("")
        }
    }
}
