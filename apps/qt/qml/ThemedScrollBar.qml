import QtQuick
import QtQuick.Controls.Basic as Controls

// The thin bar every scrolling page shows while it can scroll.
Controls.ScrollBar {
    id: bar
    policy: Controls.ScrollBar.AsNeeded
    contentItem: Rectangle {
        implicitWidth: 6
        radius: 3
        color: Theme.alpha(Theme.m3onSurfaceVariant, bar.pressed ? 0.5 : 0.3)
    }
}
