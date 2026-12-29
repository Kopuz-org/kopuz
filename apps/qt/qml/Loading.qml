import QtQuick
import QtQuick.Shapes

Item {
    id: loading
    property real size: 48
    property bool contained: false
    property color color: contained ? (Theme.material ? Theme.m3onPrimaryContainer : Theme.m3onSecondaryContainer) : Theme.primaryIndicator

    Accessible.role: Accessible.ProgressBar
    Accessible.name: Api.t("mac_loading")
    implicitWidth: size
    implicitHeight: size

    readonly property bool animating: visible && Theme.spatial && Desktop.showing(Window.window)
    property real pulse: 1
    property real turn: 0
    property real morph: 0

    // Soft burst, nine-sided cookie, pentagon, pill, sunny, four-sided cookie and oval.
    readonly property int shapes: 7
    function shapeRadius(index, angle) {
        switch (index % shapes) {
        case 0:
            return 0.88 + 0.12 * Math.cos(angle * 10)
        case 1:
            return 0.93 + 0.07 * Math.cos(angle * 9)
        case 2:
            return 0.91 + 0.07 * Math.cos(angle * 5) + 0.02 * Math.cos(angle * 10)
        case 3:
            return 0.82 + 0.18 * Math.cos(angle * 2) - 0.03 * Math.cos(angle * 4)
        case 4:
            return 0.92 + 0.08 * Math.cos(angle * 8)
        case 5:
            return 0.86 + 0.14 * Math.cos(angle * 4)
        default:
            return 0.88 + 0.12 * Math.cos(angle * 2 + Math.PI / 2)
        }
    }

    SequentialAnimation on pulse {
        running: !Theme.material && loading.animating
        loops: Animation.Infinite
        onRunningChanged: if (!running) loading.pulse = 1
        NumberAnimation { to: 0.9; duration: 650; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.emphasized }
        NumberAnimation { to: 1.0; duration: 650; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.emphasized }
    }

    SequentialAnimation on morph {
        running: Theme.material && loading.animating
        loops: Animation.Infinite
        onRunningChanged: if (!running) loading.morph = 0
        NumberAnimation { from: 0; to: 1; duration: 650; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.emphasized }
        NumberAnimation { from: 1; to: 2; duration: 650; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.emphasized }
        NumberAnimation { from: 2; to: 3; duration: 650; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.emphasized }
        NumberAnimation { from: 3; to: 4; duration: 650; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.emphasized }
        NumberAnimation { from: 4; to: 5; duration: 650; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.emphasized }
        NumberAnimation { from: 5; to: 6; duration: 650; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.emphasized }
        NumberAnimation { from: 6; to: 7; duration: 650; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.emphasized }
    }

    NumberAnimation on turn {
        running: loading.animating
        loops: Animation.Infinite
        from: 0
        to: 360
        duration: Theme.material ? 4550 : 1300
    }

    Rectangle {
        anchors.fill: parent
        visible: Theme.material && loading.contained
        radius: width / 2
        color: Theme.primaryContainer
    }

    Shape {
        anchors.centerIn: parent
        width: loading.size
        height: loading.size
        rotation: loading.turn
        scale: Theme.material ? 1 : loading.pulse
        preferredRendererType: Shape.CurveRenderer

        ShapePath {
            fillColor: loading.color
            strokeWidth: -1
            PathPolyline {
                path: {
                    const points = []
                    const half = loading.size / 2
                    if (!Theme.material) {
                        const lobes = 7
                        const steps = 56
                        const radius = loading.size * 0.42
                        const depth = 0.12
                        for (let step = 0; step <= steps; step++) {
                            const angle = step / steps * Math.PI * 2
                            const r = radius * (1 - depth + depth * Math.cos(angle * lobes))
                            points.push(Qt.point(half + Math.cos(angle) * r, half + Math.sin(angle) * r))
                        }
                        return points
                    }
                    const steps = 72
                    const baseRadius = loading.size * 38 / 96
                    const phase = loading.morph % loading.shapes
                    const first = Math.floor(phase)
                    const next = (first + 1) % loading.shapes
                    const blend = phase - first
                    for (let step = 0; step <= steps; step++) {
                        const angle = step / steps * Math.PI * 2
                        const r0 = loading.shapeRadius(first, angle)
                        const r1 = loading.shapeRadius(next, angle)
                        const r = baseRadius * (r0 + (r1 - r0) * blend)
                        points.push(Qt.point(half + Math.cos(angle) * r, half + Math.sin(angle) * r))
                    }
                    return points
                }
            }
        }
    }
}
