import QtQuick

/// The Material 3 Expressive slider, measured as the GPUI skin measures it: an 8 unit track, a
/// 4 by 26 handle bar standing in a 5 unit gap either side, the rest of the track in the
/// secondary container with a stop dot at its end. When `wavy`, the played part becomes a sine
/// wave that travels one wavelength every 1.6 seconds and flattens back into the track when the
/// music stops. The Kopuz look draws instead a thin rounded track, filled to the value, with a
/// round knob that shows while the pointer is over it. Reports values while dragged and commits
/// on release.
Item {
    id: slider
    readonly property bool classic: !Theme.material
    property real value: 0
    property bool wavy: false
    property bool disabled: false
    property bool stepWheel: false
    property color active: classic ? Theme.m3onSurface : Theme.primary
    property color inactive: classic ? Theme.alpha(Theme.m3onSurface, 0.16) : Theme.secondaryContainer
    /// Everything scales from the hit height, as the GPUI slider's does from its 24 unit hit.
    property real hit: 24

    signal moved(real value)
    signal committed(real value)

    readonly property real s: hit / 24
    readonly property real track: classic ? 4 : Math.max(6, Math.min(14, 8 * s))
    readonly property real handleHeight: Math.max(24, Math.min(40, 26 * s))
    readonly property real gap: Math.max(4, Math.min(6.5, 5 * s))
    readonly property real waveAmplitude: Math.max(1.8, Math.min(3.8, 2.4 * s))
    readonly property real wavelength: Math.max(20, Math.min(36, 24 * s))
    readonly property real waveThickness: Math.max(3.5, Math.min(5.5, track * 0.55))

    implicitHeight: classic ? 16 : handleHeight + 4
    implicitWidth: 160
    opacity: disabled ? 0.38 : 1

    readonly property bool dragging: area.pressed
    readonly property real shown: area.pressed ? area.held : Math.max(0, Math.min(1, value))
    readonly property real handleX: shown * width
    property real amplitude: wavy && !classic && !area.pressed && !disabled ? waveAmplitude : 0
    property real phase: 0

    Behavior on amplitude {
        NumberAnimation { duration: Theme.anim.defaultSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.standard }
    }

    Timer {
        interval: 33
        repeat: true
        running: slider.visible && slider.amplitude > 0.01
        onTriggered: {
            slider.phase = (slider.phase + interval / 1000 * Math.PI * 2 / 1.6) % (Math.PI * 2)
            wave.requestPaint()
        }
    }

    readonly property real activeEnd: classic ? handleX : Math.max(0, handleX - 2 - gap)
    readonly property real restStart: classic ? 0 : Math.min(width, handleX + 2 + gap)

    Rectangle {
        id: flat
        visible: slider.amplitude <= 0.01 && width > 1
        anchors.verticalCenter: parent.verticalCenter
        width: slider.activeEnd
        height: slider.track
        topLeftRadius: height / 2
        bottomLeftRadius: height / 2
        topRightRadius: slider.classic ? height / 2 : 2
        bottomRightRadius: slider.classic ? height / 2 : 2
        color: slider.active
        z: 1
    }

    Canvas {
        id: wave
        anchors.fill: parent
        visible: slider.amplitude > 0.01
        renderStrategy: Canvas.Cooperative
        onPaint: {
            const context = getContext("2d")
            context.reset()
            const end = slider.activeEnd
            const mix = slider.amplitude / slider.waveAmplitude
            const thickness = slider.track + (slider.waveThickness - slider.track) * Math.min(1, mix)
            if (end <= thickness / 2)
                return
            const middle = height / 2
            const k = Math.PI * 2 / slider.wavelength
            context.lineCap = "round"
            context.lineWidth = thickness
            context.strokeStyle = slider.active
            context.beginPath()
            const start = thickness / 2
            const stop = end - thickness / 2
            context.moveTo(start, middle + Math.sin(start * k - slider.phase) * slider.amplitude)
            for (let x = start + 1.5; x < stop; x += 1.5)
                context.lineTo(x, middle + Math.sin(x * k - slider.phase) * slider.amplitude)
            context.lineTo(stop, middle + Math.sin(stop * k - slider.phase) * slider.amplitude)
            context.stroke()
        }
    }

    onShownChanged: if (wave.visible) wave.requestPaint()
    onWidthChanged: if (wave.visible) wave.requestPaint()
    onActiveChanged: if (wave.visible) wave.requestPaint()

    Rectangle {
        visible: width > 1
        x: slider.restStart
        anchors.verticalCenter: parent.verticalCenter
        width: Math.max(0, slider.width - x)
        height: slider.track
        topLeftRadius: slider.classic ? height / 2 : 2
        bottomLeftRadius: slider.classic ? height / 2 : 2
        topRightRadius: height / 2
        bottomRightRadius: height / 2
        color: slider.inactive

        Rectangle {
            visible: !slider.classic && parent.width > slider.track * 1.5
            width: 4
            height: 4
            radius: 2
            anchors.verticalCenter: parent.verticalCenter
            anchors.right: parent.right
            anchors.rightMargin: (slider.track - 4) / 2
            color: slider.active
        }
    }

    Rectangle {
        visible: slider.classic && !slider.disabled && (area.containsMouse || area.pressed)
        width: 12
        height: 12
        radius: 6
        x: slider.handleX - width / 2
        z: 2
        anchors.verticalCenter: parent.verticalCenter
        color: Theme.m3onSurface
    }

    Rectangle {
        id: handle
        visible: !slider.classic
        width: area.pressed ? 2.5 : 4
        height: area.pressed ? slider.handleHeight + 3 : slider.handleHeight
        x: slider.handleX - width / 2
        anchors.verticalCenter: parent.verticalCenter
        radius: width / 2
        color: slider.active
        Behavior on width { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
        Behavior on height { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
    }

    MouseArea {
        id: area
        property real held: 0
        anchors.fill: parent
        anchors.topMargin: -4
        anchors.bottomMargin: -4
        enabled: !slider.disabled
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        preventStealing: true

        function at(x) {
            return Math.max(0, Math.min(1, x / Math.max(1, slider.width)))
        }
        onPressed: mouse => {
            held = at(mouse.x)
            slider.moved(held)
        }
        onPositionChanged: mouse => {
            if (pressed) {
                held = at(mouse.x)
                slider.moved(held)
            }
        }
        onReleased: mouse => slider.committed(at(mouse.x))
        onWheel: wheel => {
            if (!slider.stepWheel) {
                wheel.accepted = false
                return
            }
            const next = Math.max(0, Math.min(1, slider.value + (wheel.angleDelta.y > 0 ? 0.05 : -0.05)))
            slider.moved(next)
            slider.committed(next)
        }
    }
}
