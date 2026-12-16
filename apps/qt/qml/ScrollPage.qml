import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Flickable {
    id: page
    default property alias content: column.data
    property real topPadding: Theme.spacing.extraLarge
    property real gap: 32
    property alias scrollEdges: indicator.edges
    property alias headerInset: indicator.headerInset
    readonly property bool scrolledUnder: indicator.edges.before
    readonly property real controls: Nav.floatingInset

    contentWidth: width
    // Trailing breathing room should never make a short page scroll.
    readonly property real bodyHeight: column.implicitHeight + topPadding
    contentHeight: bodyHeight > height ? bodyHeight + Theme.spacing.large * 2 : bodyHeight
    bottomMargin: controls
    boundsBehavior: Flickable.StopAtBounds
    flickDeceleration: 4000
    maximumFlickVelocity: 6000
    clip: true
    property Wheel wheel: Wheel { flick: page }

    ScrollBar.vertical: ThemedScrollBar {
        id: indicator
        controlInset: page.controls
        edges.sideInset: edges.barInset ? Theme.spacing.large : 0
    }

    ColumnLayout {
        id: column
        y: page.topPadding
        width: page.width
        spacing: page.gap
    }
}
