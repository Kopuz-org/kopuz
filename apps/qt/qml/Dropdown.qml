import QtQuick
import QtQuick.Layouts

Rectangle {
    id: button
    property string text
    signal clicked

    implicitWidth: Math.min(280, Math.max(140, label.implicitWidth + 56))
    implicitHeight: 40
    radius: Theme.material ? Theme.rounding.small : Theme.rounding.large
    color: area.containsMouse ? Theme.surfaceContainerHighest : Theme.surfaceContainerHigh
    border.width: 1
    border.color: Theme.outlineVariant
    Behavior on color { ColorAnimation { duration: Theme.anim.effects } }

    StateLayer {
        id: area
        radius: button.radius
        label: button.text
        role: Accessible.ComboBox
        onActivated: button.clicked()
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 14
        anchors.rightMargin: 8
        spacing: 6
        AppText {
            id: label
            Layout.fillWidth: true
            text: button.text
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.normal
            elide: Text.ElideRight
        }
        Icon {
            name: "expand_more"
            size: 20
            color: Theme.m3onSurfaceVariant
        }
    }
}
