import QtQuick

Rectangle {
    property bool floating: false
    color: Theme.surface
    radius: Theme.paneRadius
    clip: true
    PaneCorners { radius: parent.floating ? 0 : parent.radius }
}
