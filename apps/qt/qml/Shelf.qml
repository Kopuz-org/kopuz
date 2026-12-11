import QtQuick
import QtQuick.Layouts

/// A titled row of tiles that scrolls sideways.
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
        Text {
            visible: shelf.strapline.length > 0
            text: shelf.strapline.toUpperCase()
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.smaller
            font.weight: Font.DemiBold
            font.letterSpacing: 0.8
        }
        Text {
            text: shelf.title
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.title
            font.weight: Font.Bold
        }
    }

    ListView {
        id: list
        Layout.fillWidth: true
        Layout.preferredHeight: shelf.tileWidth + 60
        orientation: ListView.Horizontal
        spacing: 18
        leftMargin: Theme.spacing.extraLarge
        rightMargin: Theme.spacing.extraLarge
        clip: false
        boundsBehavior: Flickable.StopAtBounds
        property Wheel wheel: Wheel { flick: list; horizontal: true }
        cacheBuffer: 400
    }
}
