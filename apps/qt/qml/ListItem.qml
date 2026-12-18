import QtQuick
import QtQuick.Layouts

Item {
    id: item
    property string icon
    property string title
    property string subtitle
    property string accessibleDescription
    property bool highlighted: false
    property Item trailing: null
    signal clicked

    implicitHeight: Math.max(subtitle ? 68 : 56, line.implicitHeight + 16)

    Rectangle {
        anchors.fill: parent
        radius: Theme.rounding.normal
        color: item.highlighted ? Theme.secondaryContainer : "transparent"
        StateLayer {
            radius: parent.radius
            label: item.title
            Accessible.description: item.accessibleDescription
            onActivated: item.clicked()
        }
    }

    RowLayout {
        id: line
        anchors.fill: parent
        anchors.leftMargin: 16
        anchors.rightMargin: 16
        spacing: 16

        Icon {
            visible: item.icon.length > 0
            name: item.icon
            size: 22
            color: item.highlighted ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
        }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 2
            AppText {
                Layout.fillWidth: true
                text: item.title
                color: item.highlighted ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                font.pixelSize: Theme.font.larger
                elide: Text.ElideRight
            }
            AppText {
                Layout.fillWidth: true
                visible: item.subtitle.length > 0
                text: item.subtitle
                color: item.highlighted ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.normal
                elide: Text.ElideRight
            }
        }
        Item {
            id: end
            visible: !!item.trailing
            implicitWidth: item.trailing ? item.trailing.implicitWidth : 0
            implicitHeight: item.trailing ? item.trailing.implicitHeight : 0
        }
    }

    onTrailingChanged: if (trailing) trailing.parent = end
}
