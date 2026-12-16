import QtQuick

Rectangle {
    property bool floating: false
    color: Theme.surface
    radius: Theme.corner(Theme.material ? 24 : 0)
    clip: true
    PaneCorners { radius: parent.floating ? 0 : parent.radius }
}
