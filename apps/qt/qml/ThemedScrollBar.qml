import QtQuick
import QtQuick.Controls.Basic as Controls

Controls.ScrollBar {
    id: bar
    readonly property Flickable viewport: parent as Flickable
    property color surface: Theme.surface
    property real sideInset: 0
    property real headerInset: 0
    property real controlInset: 0
    property bool fadeEdges: true
    readonly property ScrollEdges edges: ScrollEdges {
        visible: bar.fadeEdges
        viewport: bar.viewport
        horizontal: bar.horizontal
        surface: bar.surface
        leadingInset: bar.headerInset
        sideInset: bar.sideInset
    }
    z: 3
    readonly property bool engaged: hovered || pressed
    readonly property bool persistent: policy === Controls.ScrollBar.AlwaysOn || Desktop.persistentScrollbars
    readonly property real endInset: Math.min((horizontal ? width : height) / 4, Theme.paneRadius || Theme.unit)
    readonly property bool overflow: size > 0 && size < 1 && (!viewport || (horizontal
        ? viewport.contentWidth + viewport.leftMargin + viewport.rightMargin > viewport.width
        : viewport.contentHeight + viewport.topMargin + viewport.bottomMargin > viewport.height))
    policy: Controls.ScrollBar.AsNeeded
    visible: policy !== Controls.ScrollBar.AlwaysOff && overflow
    hoverEnabled: true
    padding: 0
    horizontalPadding: horizontal ? endInset : 0
    topPadding: horizontal ? 0 : Math.min(height / 2, endInset + headerInset + edges.barInset)
    bottomPadding: horizontal ? 0 : Math.min(height / 2, endInset + controlInset)
    minimumSize: Math.min(1, Theme.spacing.normal * 2 / Math.max(1, horizontal ? availableWidth : availableHeight))
    background: null

    // Wheel and keyboard scrolling change the position without starting a flick.
    onPositionChanged: if (visible && !persistent) linger.restart()
    onEngagedChanged: if (!engaged && !persistent) linger.restart()
    Timer { id: linger; interval: 700 }

    contentItem: Item {
        implicitWidth: Theme.spacing.larger
        implicitHeight: Theme.spacing.larger
        opacity: bar.persistent || bar.active || bar.engaged || linger.running ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: Theme.anim.small } }

        Rectangle {
            objectName: "scrollThumb"
            // Hug the outer edge, or the thumb covers the end of the rows beside it.
            readonly property real inset: Theme.unit / 3
            x: bar.horizontal ? 0 : bar.mirrored ? inset : parent.width - width - inset
            y: bar.horizontal ? parent.height - height - inset : 0
            property real thickness: bar.engaged ? Theme.unit : Math.max(2, Math.round(Theme.unit / 2))
            width: bar.horizontal ? parent.width : thickness
            height: bar.horizontal ? thickness : parent.height
            radius: thickness / 2
            color: Theme.alpha(Theme.m3onSurface, bar.pressed ? 0.65 : bar.hovered ? 0.46 : 0.28)
            Behavior on thickness { NumberAnimation { duration: Theme.anim.fastSpatial } }
            Behavior on color { ColorAnimation { duration: Theme.anim.small } }
        }
    }
}
