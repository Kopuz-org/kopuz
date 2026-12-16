import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Flickable {
    id: page
    default property alias content: column.data
    property real topPadding: Theme.spacing.extraLarge
    property real gap: 32

    contentWidth: width
    // Trailing breathing room should never make a short page scroll.
    readonly property real bodyHeight: column.implicitHeight + topPadding
    contentHeight: bodyHeight > height ? bodyHeight + Theme.spacing.large * 2 : bodyHeight
    boundsBehavior: Flickable.StopAtBounds
    flickDeceleration: 4000
    maximumFlickVelocity: 6000
    clip: true
    property Wheel wheel: Wheel { flick: page }

    ScrollBar.vertical: ThemedScrollBar {}

    ColumnLayout {
        id: column
        y: page.topPadding
        width: page.width
        spacing: page.gap
    }
}
