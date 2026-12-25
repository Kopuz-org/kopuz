import QtQuick
import QtQuick.Layouts

Item {
    id: trigger
    property string label: Api.t("search")
    readonly property string binding: Commands.get("app.palette")?.keys[0] || ""
    property bool topStrip: false
    readonly property bool compact: width < (topStrip ? 180 : Theme.font.normal * 8)
    implicitHeight: Theme.font.larger + (Theme.material ? Theme.spacing.extraLarge : Theme.spacing.larger)
    implicitWidth: Theme.font.normal * 30
    Layout.minimumWidth: implicitHeight

    IconButton {
        anchors.centerIn: parent
        visible: trigger.compact
        icon: "search"
        size: Math.min(trigger.width > 0 ? trigger.width : trigger.implicitHeight, trigger.height > 0 ? trigger.height : trigger.implicitHeight)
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
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: Theme.spacing.normal
            anchors.rightMargin: Theme.spacing.smaller
            spacing: Theme.spacing.small
            Icon { name: "search"; size: Theme.font.larger; color: Theme.m3onSurfaceVariant }
            AppText {
                Layout.fillWidth: true
                text: trigger.label
                elide: Text.ElideRight
                color: Theme.m3onSurfaceVariant
            }
            Rectangle {
                visible: trigger.width > Theme.font.normal * 14 && !!trigger.binding
                implicitWidth: key.implicitWidth + Theme.spacing.normal
                implicitHeight: key.implicitHeight + Theme.spacing.small
                color: Theme.surfaceContainerHighest
                radius: Theme.rounding.small
                AppText {
                    color: Theme.m3onSurface
                    id: key
                    anchors.centerIn: parent
                    text: Commands.keyLabel(trigger.binding)
                    font.pixelSize: Theme.font.smaller
                }
            }
        }
        StateLayer {
            objectName: "quickSearch"
            label: trigger.label
            radius: parent.radius
            onActivated: Nav.paletteRequested("")
        }
    }
}
