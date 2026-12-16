import QtQuick
import QtQuick.Controls.Basic as Controls

Controls.ScrollBar {
    id: bar
    policy: Controls.ScrollBar.AsNeeded
    hoverEnabled: true
    padding: 3
    visible: policy === Controls.ScrollBar.AlwaysOn || (policy === Controls.ScrollBar.AsNeeded && size < 1)
    minimumSize: Math.min(1, 24 / Math.max(1, horizontal ? availableWidth : availableHeight))
    contentItem: Rectangle {
        implicitWidth: 6
        implicitHeight: 6
        radius: Theme.corner(4)
        color: bar.pressed ? Theme.primary : bar.hovered ? Theme.m3onSurfaceVariant : Theme.outline
        Behavior on color { ColorAnimation { duration: Theme.anim.small } }
    }
}
