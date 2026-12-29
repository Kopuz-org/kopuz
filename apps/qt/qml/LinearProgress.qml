import QtQuick
import QtQuick.Shapes

Item {
    id: bar
    property real value: -1
    readonly property bool indeterminate: value < 0
    Accessible.role: Accessible.ProgressBar
    Accessible.name: indeterminate ? Api.t("mac_loading") : Math.round(value * 100) + "%"
    implicitHeight: Theme.material ? 10 : 4

    readonly property real fraction: Math.max(0, Math.min(1, bar.value))
    property real shownFraction: fraction
    Behavior on shownFraction {
        NumberAnimation {
            duration: Theme.anim.normal
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.curve.standard
        }
    }

    readonly property real trackHeight: 4
    readonly property real gap: shownFraction > 0.005 && shownFraction < 0.995 ? 4 : 0
    readonly property real waveAmplitude: Theme.material && Theme.spatial ? 3 : 0
    readonly property real wavelength: indeterminate ? 20 : 40
    property real phase: 0
    property real sweepProgress: 0

    readonly property real materialActiveWidth: shownFraction * Math.max(0, bar.width - gap)
    readonly property real materialTrackStart: shownFraction > 0.005 ? Math.min(bar.width, materialActiveWidth + gap) : 0

    FrameAnimation {
        id: waveAnim
        running: bar.visible && Theme.material && Theme.spatial && Desktop.showing(bar.Window.window)
            && (bar.indeterminate || bar.shownFraction > 0.005)
        onTriggered: {
            const dt = Math.min(0.05, Math.max(0, waveAnim.frameTime))
            bar.phase = (bar.phase + dt * Math.PI * 2 / 1.4) % (Math.PI * 2)
        }
    }

    NumberAnimation on sweepProgress {
        running: Theme.material && bar.indeterminate && bar.visible && Theme.spatial && Desktop.showing(bar.Window.window)
        loops: Animation.Infinite
        from: 0
        to: 1
        duration: 1600
        easing.type: Easing.InOutCubic
    }

    readonly property real sweepSpan: Math.max(24, width * 0.34)
    readonly property real sweepStart: Theme.spatial ? sweepProgress * (width + sweepSpan) - sweepSpan : (width - sweepSpan) / 2

    function wavePoints(startX, endX) {
        const pts = []
        const mid = bar.height / 2
        // The wave flattens near both ends so the caps meet the track cleanly.
        const amp = !bar.indeterminate && (bar.shownFraction < 0.1 || bar.shownFraction > 0.95) ? 0 : bar.waveAmplitude
        const k = Math.PI * 2 / bar.wavelength
        const x0 = Math.max(2, startX)
        const x1 = Math.min(bar.width - 2, endX)
        if (x1 <= x0)
            return pts
        const step = bar.wavelength / 20
        for (let x = x0; x < x1; x += step)
            pts.push(Qt.point(x, mid + Math.sin(x * k - bar.phase) * amp))
        pts.push(Qt.point(x1, mid + Math.sin(x1 * k - bar.phase) * amp))
        return pts
    }

    Rectangle {
        visible: Theme.material && !bar.indeterminate && width > 1
        x: bar.materialTrackStart
        anchors.verticalCenter: parent.verticalCenter
        width: Math.max(0, bar.width - x)
        height: bar.trackHeight
        radius: height / 2
        color: Theme.secondaryContainer

        Rectangle {
            visible: bar.shownFraction < 0.99 && parent.width >= bar.trackHeight
            width: bar.trackHeight
            height: bar.trackHeight
            radius: width / 2
            anchors.verticalCenter: parent.verticalCenter
            anchors.right: parent.right
            color: Theme.primaryIndicator
        }
    }

    Shape {
        visible: Theme.material && !bar.indeterminate && bar.materialActiveWidth > 2
        anchors.fill: parent
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            strokeColor: Theme.primaryIndicator
            strokeWidth: bar.trackHeight
            fillColor: "transparent"
            capStyle: ShapePath.RoundCap
            joinStyle: ShapePath.RoundJoin
            PathPolyline {
                path: Theme.material && !bar.indeterminate ? bar.wavePoints(2, bar.materialActiveWidth - 2) : []
            }
        }
    }

    Rectangle {
        visible: Theme.material && bar.indeterminate && width > 0
        anchors.verticalCenter: parent.verticalCenter
        width: Math.max(0, bar.sweepStart - 4)
        height: bar.trackHeight
        radius: height / 2
        color: Theme.secondaryContainer
    }
    Rectangle {
        visible: Theme.material && bar.indeterminate && width > 0
        anchors.verticalCenter: parent.verticalCenter
        x: Math.max(0, bar.sweepStart + bar.sweepSpan + 4)
        width: Math.max(0, bar.width - x)
        height: bar.trackHeight
        radius: height / 2
        color: Theme.secondaryContainer
    }

    Shape {
        visible: Theme.material && bar.indeterminate && bar.width > 8
        anchors.fill: parent
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            strokeColor: Theme.primaryIndicator
            strokeWidth: bar.trackHeight
            fillColor: "transparent"
            capStyle: ShapePath.RoundCap
            joinStyle: ShapePath.RoundJoin
            PathPolyline {
                path: {
                    if (!Theme.material || !bar.indeterminate || bar.width <= 8)
                        return []
                    return bar.wavePoints(bar.sweepStart + 2, bar.sweepStart + bar.sweepSpan - 2)
                }
            }
        }
    }

    Rectangle {
        visible: !Theme.material && !bar.indeterminate && width > 0
        width: bar.fraction * Math.max(0, bar.width - bar.gap)
        height: parent.height
        radius: height / 2
        color: Theme.primaryIndicator
        Behavior on width { NumberAnimation { duration: Theme.anim.normal; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.standard } }
    }
    Rectangle {
        visible: !Theme.material && !bar.indeterminate && width > 0
        x: bar.fraction * Math.max(0, bar.width - bar.gap) + bar.gap
        width: Math.max(0, bar.width - x)
        height: parent.height
        radius: height / 2
        color: Theme.secondaryContainer
    }

    Rectangle {
        visible: !Theme.material && bar.indeterminate
        anchors.fill: parent
        radius: height / 2
        color: Theme.secondaryContainer
        clip: true
        Rectangle {
            id: sweep
            width: parent.width * 0.3
            height: parent.height
            radius: height / 2
            color: Theme.primaryIndicator
            property real offset: 0
            x: Theme.spatial ? offset : (bar.width - width) / 2
            NumberAnimation on offset {
                running: !Theme.material && bar.indeterminate && bar.visible && Theme.spatial
                loops: Animation.Infinite
                from: -sweep.width
                to: bar.width
                duration: 1400
                easing.type: Easing.InOutCubic
            }
        }
    }
}
