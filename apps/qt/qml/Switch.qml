import QtQuick

/// The Material 3 switch: the handle grows when on and shows a check, springing across.
Item {
    id: control
    property bool checked: false
    signal toggled(bool value)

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
        property real d: area.pressed ? 28 : control.checked ? 24 : 16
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
            color: Theme.m3onPrimaryContainer
        }
    }

    MouseArea {
        id: area
        anchors.fill: parent
        cursorShape: Qt.PointingHandCursor
        onClicked: control.toggled(!control.checked)
    }
}
