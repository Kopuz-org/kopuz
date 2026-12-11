import QtQuick

/// Material's state layer: a tint over the control on hover and press, and a ripple that grows
/// from the pointer. Fill a control with it and handle `clicked`.
MouseArea {
    id: stateLayer
    property color color: Theme.m3onSurface
    property real radius: 0
    property bool disabled: false

    anchors.fill: parent
    hoverEnabled: true
    cursorShape: disabled ? Qt.ArrowCursor : Qt.PointingHandCursor
    enabled: !disabled

    Rectangle {
        id: tint
        anchors.fill: parent
        radius: stateLayer.radius
        color: stateLayer.color
        opacity: stateLayer.pressed ? 0.12 : stateLayer.containsMouse ? 0.08 : 0

        Behavior on opacity {
            NumberAnimation {
                duration: Theme.anim.small
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.standard
            }
        }
    }

    Item {
        anchors.fill: parent
        clip: true
        visible: ripple.opacity > 0

        Rectangle {
            id: ripple
            property real cx: 0
            property real cy: 0
            x: cx - width / 2
            y: cy - height / 2
            width: 0
            height: width
            radius: width / 2
            color: stateLayer.color
            opacity: 0
        }
    }

    onPressed: mouse => {
        ripple.cx = mouse.x
        ripple.cy = mouse.y
        rippleAnimation.restart()
    }

    SequentialAnimation {
        id: rippleAnimation
        PropertyAction { target: ripple; property: "opacity"; value: 0.14 }
        PropertyAction { target: ripple; property: "width"; value: 0 }
        NumberAnimation {
            target: ripple
            property: "width"
            to: Math.hypot(stateLayer.width, stateLayer.height) * 2.2
            duration: Theme.anim.normal
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.curve.standardDecel
        }
        NumberAnimation {
            target: ripple
            property: "opacity"
            to: 0
            duration: Theme.anim.normal
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.curve.standard
        }
    }
}
