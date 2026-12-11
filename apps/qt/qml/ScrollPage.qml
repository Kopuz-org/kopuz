import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

/// A page that scrolls as one column, leaving room under it for the floating player.
Flickable {
    id: page
    default property alias content: column.data
    property real topPadding: Theme.spacing.extraLarge
    property real gap: 32

    contentWidth: width
    contentHeight: column.implicitHeight + topPadding + 40
    boundsBehavior: Flickable.StopAtBounds
    flickDeceleration: 4000
    maximumFlickVelocity: 6000
    clip: true
    property Wheel wheel: Wheel { flick: page }

    ScrollBar.vertical: ScrollBar {
        id: bar
        policy: ScrollBar.AsNeeded
        contentItem: Rectangle {
            implicitWidth: 6
            radius: 3
            color: Theme.alpha(Theme.m3onSurfaceVariant, bar.pressed ? 0.5 : 0.3)
        }
    }

    ColumnLayout {
        id: column
        y: page.topPadding
        width: page.width
        spacing: page.gap
    }
}
