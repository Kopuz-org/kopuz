import QtQuick

Rectangle {
    property bool floating: false
    color: Theme.surface
    radius: Theme.paneRadius
    border.width: floating ? 1 : 0
    border.color: Theme.outlineVariant
    clip: true
    PaneCorners { radius: parent.floating ? 0 : parent.radius }
    // The scroll edges inside reach the sides, so draw the outline above them.
    Rectangle {
        visible: parent.floating
        anchors.fill: parent
        z: 11
        radius: parent.radius
        color: "transparent"
        border.width: 1
        border.color: Theme.outlineVariant
    }
}
