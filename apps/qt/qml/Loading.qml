import QtQuick
import QtQuick.Shapes

Item {
    id: loading
    property real size: 48
    property color color: Theme.primaryIndicator

    Accessible.role: Accessible.ProgressBar
    Accessible.name: Api.t("mac_loading")
    implicitWidth: size
    implicitHeight: size

    property real pulse: 1
    property real turn: 0

    SequentialAnimation on pulse {
        running: loading.visible && Theme.spatial
        loops: Animation.Infinite
        NumberAnimation { to: 0.9; duration: 650; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.emphasized }
        NumberAnimation { to: 1.0; duration: 650; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.emphasized }
    }
    NumberAnimation on turn {
        running: loading.visible && Theme.spatial
        loops: Animation.Infinite
        from: 0
        to: 360
        duration: 1300
    }

    Shape {
        anchors.centerIn: parent
        width: loading.size
        height: loading.size
        rotation: loading.turn
        scale: loading.pulse
        preferredRendererType: Shape.CurveRenderer

        ShapePath {
            fillColor: loading.color
            strokeWidth: -1
            PathPolyline {
                path: {
                    const points = []
                    const lobes = 7
                    const steps = 56
                    const radius = loading.size * 0.42
                    const depth = 0.12
                    for (let step = 0; step <= steps; step++) {
                        const angle = step / steps * Math.PI * 2
                        const r = radius * (1 - depth + depth * Math.cos(angle * lobes))
                        points.push(Qt.point(loading.size / 2 + Math.cos(angle) * r, loading.size / 2 + Math.sin(angle) * r))
                    }
                    return points
                }
            }
        }
    }
}
