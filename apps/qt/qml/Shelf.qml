import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: shelf
    property string title
    property string strapline
    property alias model: list.model
    property alias delegate: list.delegate
    property real tileWidth: 176

    spacing: 12

    ColumnLayout {
        Layout.leftMargin: Theme.spacing.extraLarge
        spacing: 2
        AppText {
            visible: shelf.strapline.length > 0
            text: shelf.strapline.toUpperCase()
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.smaller
            font.weight: Font.DemiBold
            font.letterSpacing: 0.8
        }
        AppText {
            text: shelf.title
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.title
            font.weight: Font.Bold
        }
    }

    Item {
        Layout.fillWidth: true
        Layout.preferredHeight: shelf.tileWidth + 60
        ListView {
            id: list
            anchors.fill: parent
            orientation: ListView.Horizontal
            spacing: 18
            leftMargin: Theme.spacing.extraLarge
            rightMargin: Theme.spacing.extraLarge
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            property Wheel wheel: Wheel { flick: list; horizontal: true }
            cacheBuffer: 400
        }
        Rectangle {
            visible: !list.atXBeginning && list.contentWidth + list.leftMargin + list.rightMargin > list.width
            anchors.left: parent.left
            anchors.top: parent.top
            anchors.bottom: parent.bottom
            width: Theme.spacing.extraLarge
            z: 2
            gradient: Gradient {
                orientation: Gradient.Horizontal
                GradientStop { position: 0; color: Theme.surface }
                GradientStop { position: 1; color: Theme.alpha(Theme.surface, 0) }
            }
        }
        Rectangle {
            visible: !list.atXEnd && list.contentWidth + list.leftMargin + list.rightMargin > list.width
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.bottom: parent.bottom
            width: Theme.spacing.extraLarge
            z: 2
            gradient: Gradient {
                orientation: Gradient.Horizontal
                GradientStop { position: 0; color: Theme.alpha(Theme.surface, 0) }
                GradientStop { position: 1; color: Theme.surface }
            }
        }
    }
}
