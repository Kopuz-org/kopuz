import QtQuick

Item {
    id: control
    property bool checked: false
    property string label
    signal toggled(bool value)

    activeFocusOnTab: true
    Accessible.role: Accessible.CheckBox
    Accessible.name: label
    Accessible.checkable: true
    Accessible.checked: checked
    Accessible.onToggleAction: control.toggled(!control.checked)
    Accessible.onPressAction: control.toggled(!control.checked)
    Keys.onShortcutOverride: event => event.accepted = event.key === Qt.Key_Space || event.key === Qt.Key_Return || event.key === Qt.Key_Enter
    Keys.onPressed: event => {
        if (event.key !== Qt.Key_Space && event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter)
            return
        event.accepted = true
        if (!event.isAutoRepeat)
            control.toggled(!control.checked)
    }

    Rectangle {
        anchors.fill: parent
        anchors.margins: -4
        radius: height / 2
        color: "transparent"
        border.width: 2
        border.color: Theme.primaryIndicator
        visible: control.activeFocus
    }

    implicitWidth: 52
    implicitHeight: 32

    Rectangle {
        anchors.fill: parent
        radius: height / 2
        color: control.checked ? Theme.primary : Theme.surfaceContainerHighest
        border.width: control.checked ? 0 : 2
        border.color: Theme.outline
        Behavior on color { ColorAnimation { duration: Theme.anim.small } }
    }

    Rectangle {
        id: handle
        property real d: area.pressed ? 28 : control.checked ? 24 : area.containsMouse ? 20 : 16
        width: d
        height: d
        radius: d / 2
        anchors.verticalCenter: parent.verticalCenter
        x: control.checked ? control.width - d - (32 - d) / 2 : (32 - d) / 2
        color: control.checked ? Theme.m3onPrimary : Theme.outline
        Behavior on x { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
        Behavior on d { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }

        Icon {
            anchors.centerIn: parent
            visible: control.checked
            name: "check"
            size: 16
            color: Theme.primary
        }
    }

    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: control.toggled(!control.checked)
    }
}
