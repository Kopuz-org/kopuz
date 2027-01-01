import QtQuick

Rectangle {
    property Item view: null
    z: 3
    radius: Theme.material ? Theme.corner(12) : Theme.rounding.small
    color: "transparent"
    border.width: 2
    border.color: Theme.primaryIndicator
    visible: Desktop.keyboardNavigation && !!view && view.Window.activeFocusItem === view && view.count > 0
}
