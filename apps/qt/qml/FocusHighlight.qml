import QtQuick

Rectangle {
    property Item view: null
    z: 3
    radius: Theme.rounding.small
    color: "transparent"
    border.width: 2
    border.color: Theme.primary
    visible: !!view && view.activeFocus && view.count > 0
}
