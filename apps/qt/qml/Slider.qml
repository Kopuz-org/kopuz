import QtQuick

Item {
    id: slider
    LayoutMirroring.enabled: false
    LayoutMirroring.childrenInherit: true
    property string label: Api.t("volume")
    property color active: Theme.primaryIndicator
    property real hit: 18
    property real value: Store.muted ? 0 : Store.volume
    property bool disabled: false
    property bool moving: false
    property real keyStep: 0.05

    signal moved(real value)
    signal committed(real value)
    signal canceled

    onMoved: next => {
        Store.setVolume(next, moving)
        moving = true
    }
    onCanceled: moving = false
    onCommitted: next => {
        moving = false
        if (Store.volume !== next || Store.muted)
            Store.setVolume(next)
    }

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

    readonly property bool classic: !Theme.material
    readonly property bool dragging: area.pressed
    readonly property bool hovered: area.containsMouse
    readonly property real shown: area.pressed ? area.held : Math.max(0, Math.min(1, value))
    readonly property real handleX: shown * width
    readonly property real trackHeight: classic ? 4 : 16
    readonly property real gap: 6
    readonly property real activeEnd: classic ? handleX : Math.max(0, handleX - handle.width / 2 - gap)
    readonly property real restStart: classic ? 0 : Math.min(width, handleX + handle.width / 2 + gap)
    readonly property color trackActive: classic ? active : disabled ? Theme.m3onSurface : Theme.primary
    readonly property color trackInactive: classic ? Theme.alpha(Theme.m3onSurface, 0.16) : disabled ? Theme.alpha(Theme.m3onSurface, 0.32) : Theme.secondaryContainer

    implicitWidth: 160
    implicitHeight: classic ? 16 : 44
    opacity: disabled ? 0.38 : 1

    Rectangle {
        anchors.fill: parent
        anchors.margins: -4
        radius: height / 2
        color: "transparent"
        border.width: 2
        border.color: Theme.primaryIndicator
        visible: Desktop.keyboardNavigation && slider.activeFocus
    }

    Rectangle {
        id: inactiveTrack
        visible: width > 1
        x: slider.restStart
        anchors.verticalCenter: parent.verticalCenter
        width: Math.max(0, slider.width - x)
        height: slider.trackHeight
        radius: slider.classic ? height / 2 : 0
        topLeftRadius: slider.classic ? height / 2 : Theme.corner(2)
        bottomLeftRadius: topLeftRadius
        topRightRadius: slider.classic ? height / 2 : height / 2
        bottomRightRadius: topRightRadius
        color: slider.trackInactive

        Rectangle {
            visible: !slider.classic && parent.width >= 12
            width: 4
            height: 4
            radius: 2
            anchors.verticalCenter: parent.verticalCenter
            anchors.right: parent.right
            anchors.rightMargin: 4
            color: slider.disabled ? Theme.m3onSurface : Theme.m3onSecondaryContainer
        }
    }

    Rectangle {
        id: activeTrack
        visible: width > 1
        anchors.verticalCenter: parent.verticalCenter
        width: slider.activeEnd
        height: slider.trackHeight
        radius: slider.classic ? height / 2 : 0
        topLeftRadius: height / 2
        bottomLeftRadius: height / 2
        topRightRadius: slider.classic ? height / 2 : Theme.corner(2)
        bottomRightRadius: topRightRadius
        color: slider.trackActive
        z: 1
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
        visible: !slider.classic
        width: area.pressed || slider.activeFocus && Desktop.keyboardNavigation ? 2 : 4
        height: Math.min(44, slider.height)
        x: Math.max(0, Math.min(slider.width - width, slider.handleX - width / 2))
        anchors.verticalCenter: parent.verticalCenter
        radius: width / 2
        color: slider.trackActive
        z: 2
        Behavior on width {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }
        Behavior on height {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }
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
