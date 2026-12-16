import QtQuick
import QtQuick.Controls.Basic as Controls

Controls.ScrollBar {
    id: bar
    readonly property Flickable viewport: parent as Flickable
    readonly property bool engaged: hovered || pressed
    readonly property bool persistent: policy === Controls.ScrollBar.AlwaysOn || !!Desktop.hints.alwaysShowScrollbars
    readonly property real endInset: Math.min((horizontal ? width : height) / 4, Theme.paneRadius || Theme.unit)
    readonly property bool overflow: size > 0 && size < 1 && (!viewport || (horizontal
        ? viewport.contentWidth > viewport.width : viewport.contentHeight > viewport.height))
    policy: Controls.ScrollBar.AsNeeded
    visible: policy !== Controls.ScrollBar.AlwaysOff && overflow
    hoverEnabled: true
    padding: 0
    horizontalPadding: horizontal ? endInset : 0
    verticalPadding: horizontal ? 0 : endInset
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
            anchors.centerIn: parent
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
