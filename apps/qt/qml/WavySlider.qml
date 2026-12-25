import QtQuick

Item {
    id: slider
    LayoutMirroring.enabled: false
    LayoutMirroring.childrenInherit: true
    readonly property bool classic: !Theme.material
    property real value: 0
    property bool wavy: false
    property bool disabled: false
    readonly property bool hovered: area.containsMouse
    readonly property real hoverFraction: area.at(area.mouseX)
    property var ranges: []
    property bool scanning: false
    property color active: classic ? Theme.m3onSurface : Theme.primaryIndicator
    property color inactive: classic ? Theme.alpha(Theme.m3onSurface, 0.16) : Theme.secondaryContainer
    property real hit: 24

    property real keyStep: 0.05
    property string label
    signal moved(real value)
    signal committed(real value)
    signal canceled

    activeFocusOnTab: true
    enabled: !disabled
    Accessible.role: Accessible.Slider
    Accessible.name: label
    Accessible.focusable: !disabled
    readonly property int shownPercent: Math.round(shown * 100)
    Accessible.description: shownPercent + "%"
    Accessible.onIncreaseAction: adjust(value + keyStep)
    Accessible.onDecreaseAction: adjust(value - keyStep)

    function adjust(next) {
        if (disabled)
            return
        const bounded = Math.max(0, Math.min(1, next))
        moved(bounded)
        committed(bounded)
    }

    Keys.onShortcutOverride: event => event.accepted = Nav.plain(event) && [Qt.Key_Left, Qt.Key_Right, Qt.Key_Up, Qt.Key_Down, Qt.Key_Home, Qt.Key_End, Qt.Key_PageUp, Qt.Key_PageDown].indexOf(event.key) >= 0
    Keys.onPressed: event => {
        if (slider.disabled || !Nav.plain(event))
            return
        const now = Math.max(0, Math.min(1, slider.value))
        let next
        if (event.key === Qt.Key_Left || event.key === Qt.Key_Down)
            next = now - keyStep
        else if (event.key === Qt.Key_Right || event.key === Qt.Key_Up)
            next = now + keyStep
        else if (event.key === Qt.Key_PageUp)
            next = now + keyStep * 10
        else if (event.key === Qt.Key_PageDown)
            next = now - keyStep * 10
        else if (event.key === Qt.Key_Home)
            next = 0
        else if (event.key === Qt.Key_End)
            next = 1
        else
            return
        event.accepted = true
        slider.adjust(next)
    }

    Rectangle {
        anchors.fill: parent
        anchors.margins: -6
        radius: height / 2
        color: "transparent"
        border.width: 2
        border.color: Theme.primaryIndicator
        visible: Desktop.keyboardNavigation && slider.activeFocus
    }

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
    property real amplitude: wavy && Theme.spatial && !classic && !area.pressed && !disabled ? waveAmplitude : 0
    property real phase: 0

    Behavior on amplitude {
        NumberAnimation { duration: Theme.anim.defaultSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.standard }
    }

    Timer {
        id: waveTimer
        interval: 33
        repeat: true
        running: slider.visible && Desktop.showing(slider.Window.window) && !slider.scanning && slider.amplitude > 0.01
        onTriggered: {
            slider.phase = (slider.phase + interval / 1000 * Math.PI * 2 / 1.6) % (Math.PI * 2)
            wave.requestPaint()
        }
    }

    readonly property real activeEnd: scanning ? 0 : (classic ? handleX : Math.max(0, handleX - 2 - gap))
    readonly property real restStart: scanning ? 0 : (classic ? 0 : Math.min(width, handleX + 2 + gap))

    Rectangle {
        id: flat
        visible: !slider.scanning && slider.amplitude <= 0.01 && width > 1
        anchors.verticalCenter: parent.verticalCenter
        width: slider.activeEnd
        height: slider.track
        radius: height / 2
        topRightRadius: slider.classic ? radius : 2
        bottomRightRadius: topRightRadius
        color: slider.active
        z: 1
    }

    Canvas {
        id: wave
        anchors.fill: parent
        visible: !slider.scanning && slider.amplitude > 0.01
        renderStrategy: Canvas.Cooperative
        onPaint: {
            const context = getContext("2d")
            context.reset()
            const end = slider.activeEnd
            const mix = slider.amplitude / slider.waveAmplitude
            const thickness = slider.track + (slider.waveThickness - slider.track) * Math.min(1, mix)
            if (end <= thickness)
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

    onShownChanged: if (wave.visible && !waveTimer.running) wave.requestPaint()
    onWidthChanged: if (wave.visible) wave.requestPaint()
    onActiveChanged: if (wave.visible && !waveTimer.running) wave.requestPaint()

    Rectangle {
        visible: width > 1
        x: slider.restStart
        anchors.verticalCenter: parent.verticalCenter
        width: Math.max(0, slider.width - x)
        height: slider.track
        radius: height / 2
        topLeftRadius: slider.classic ? radius : 2
        bottomLeftRadius: topLeftRadius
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

    Repeater {
        model: slider.ranges
        delegate: Rectangle {
            required property var modelData
            anchors.verticalCenter: parent.verticalCenter
            x: Math.max(slider.restStart, modelData.start * slider.width)
            width: Math.max(0, modelData.end * slider.width - x)
            height: slider.track
            radius: height / 2
            color: Theme.alpha(slider.active, 0.4)
        }
    }
    Rectangle {
        id: scan
        anchors.verticalCenter: parent.verticalCenter
        visible: slider.scanning
        width: slider.width / 4
        height: slider.track
        radius: height / 2
        color: slider.active
        property real progress: 0.5
        x: progress * (slider.width - width)
        z: 1
        SequentialAnimation on progress {
            running: scan.visible && Theme.spatial
            loops: Animation.Infinite
            NumberAnimation { from: 0; to: 1; duration: Theme.anim.large * 3; easing.type: Easing.InOutSine }
            NumberAnimation { from: 1; to: 0; duration: Theme.anim.large * 3; easing.type: Easing.InOutSine }
        }
    }

    Rectangle {
        visible: slider.classic && !slider.disabled && (area.containsMouse || area.pressed || (Desktop.keyboardNavigation && slider.activeFocus))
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
        visible: !slider.classic && !slider.scanning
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
        onCanceled: slider.canceled()
    }
}
