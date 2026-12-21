import QtQuick

Rectangle {
    property bool floating: false
    color: Theme.surface
    radius: Theme.paneRadius
    border.width: floating ? 1 : 0
    border.color: Theme.outlineVariant
    clip: true
    PaneCorners { radius: parent.floating ? 0 : parent.radius }
}
