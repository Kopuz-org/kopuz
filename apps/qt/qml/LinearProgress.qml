import QtQuick

/// Material 3 Expressive's linear progress: the done part, a gap, the rest with a stop dot. A
/// negative `value` is indeterminate, a bar that sweeps across.
Item {
    id: bar
    property real value: -1
    readonly property bool indeterminate: value < 0
    implicitHeight: 4

    Rectangle {
        visible: !bar.indeterminate
        width: Math.max(0, Math.min(1, bar.value)) * (bar.width - 4)
        height: parent.height
        radius: height / 2
        color: Theme.primary
        Behavior on width { NumberAnimation { duration: Theme.anim.normal; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.standard } }
    }
    Rectangle {
        visible: !bar.indeterminate
        x: Math.max(0, Math.min(1, bar.value)) * (bar.width - 4) + 4
        width: Math.max(0, bar.width - x)
        height: parent.height
        radius: height / 2
        color: Theme.secondaryContainer
    }

    Rectangle {
        visible: bar.indeterminate
        anchors.fill: parent
        radius: height / 2
        color: Theme.secondaryContainer
        clip: true
        Rectangle {
            id: sweep
            width: parent.width * 0.3
            height: parent.height
            radius: height / 2
            color: Theme.primary
            NumberAnimation on x {
                running: bar.indeterminate && bar.visible
                loops: Animation.Infinite
                from: -sweep.width
                to: bar.width
                duration: 1400
                easing.type: Easing.InOutCubic
            }
        }
    }
}
