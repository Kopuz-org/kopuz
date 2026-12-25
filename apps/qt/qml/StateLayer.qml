pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Shapes

MouseArea {
    id: stateLayer
    property color color: Theme.m3onSurface
    property real radius: 0
    readonly property var surface: parent instanceof Rectangle ? parent : null
    property bool disabled: false
    property string label
    property int role: Accessible.Button
    property bool focusable: true
    readonly property bool focusVisible: activeFocus && Desktop.keyboardNavigation
    signal activated
    signal menuRequested(real x, real y)

    anchors.fill: parent
    hoverEnabled: true
    cursorShape: disabled ? Qt.ArrowCursor : Qt.PointingHandCursor
    enabled: !disabled
    activeFocusOnTab: focusable && enabled

    Accessible.role: role
    Accessible.name: label
    Accessible.focusable: focusable && enabled
    Accessible.onPressAction: if (stateLayer.enabled) stateLayer.activated()

    onClicked: mouse => {
        if (mouse.button === Qt.LeftButton)
            stateLayer.activated()
        else if (mouse.button === Qt.RightButton)
            stateLayer.menuRequested(mouse.x, mouse.y)
    }

    Keys.onShortcutOverride: event => event.accepted = stateLayer.isPress(event)
    Keys.onPressed: event => {
        if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && event.modifiers & Qt.ShiftModifier)) {
            event.accepted = true
            stateLayer.menuRequested(stateLayer.width / 2, stateLayer.height / 2)
            return
        }
        if (!stateLayer.isPress(event))
            return
        event.accepted = true
        if (!event.isAutoRepeat)
            stateLayer.activated()
    }
    function isPress(event) {
        return Nav.plain(event) &&
            ((event.key === Qt.Key_Space && role !== Accessible.PageTab) || event.key === Qt.Key_Return || event.key === Qt.Key_Enter)
    }

    Rectangle {
        anchors.fill: parent
        topLeftRadius: tint.topLeftRadius
        topRightRadius: tint.topRightRadius
        bottomLeftRadius: tint.bottomLeftRadius
        bottomRightRadius: tint.bottomRightRadius
        color: "transparent"
        border.width: 2
        border.color: visible && stateLayer.surface && stateLayer.surface.color.a > 0.8
            ? Theme.readable(Theme.primary, stateLayer.surface.color, 3) : Theme.primaryIndicator
        objectName: "focusRing"
        visible: stateLayer.focusVisible
        z: 1
    }

    Rectangle {
        id: tint
        anchors.fill: parent
        topLeftRadius: stateLayer.surface ? stateLayer.surface.topLeftRadius : stateLayer.radius
        topRightRadius: stateLayer.surface ? stateLayer.surface.topRightRadius : stateLayer.radius
        bottomLeftRadius: stateLayer.surface ? stateLayer.surface.bottomLeftRadius : stateLayer.radius
        bottomRightRadius: stateLayer.surface ? stateLayer.surface.bottomRightRadius : stateLayer.radius
        color: stateLayer.color
        opacity: stateLayer.pressed ? 0.12 : stateLayer.containsMouse || stateLayer.focusVisible ? 0.08 : 0

        Behavior on opacity {
            NumberAnimation {
                duration: Theme.anim.small
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.standard
            }
        }
    }

    // Draw the wave inside the same outline as the hover tint, including
    // asymmetric ends on connected buttons and grouped rows.
    Loader {
        id: ripple
        anchors.fill: parent
        property real cx: 0
        property real cy: 0
        property real reach: 0
        opacity: 0
        active: opacity > 0
        sourceComponent: Shape {
            preferredRendererType: Shape.CurveRenderer
            ShapePath {
                strokeWidth: -1
                fillGradient: RadialGradient {
                    centerX: ripple.cx
                    centerY: ripple.cy
                    focalX: centerX
                    focalY: centerY
                    centerRadius: Math.max(1, ripple.reach)
                    GradientStop { position: 0.98; color: stateLayer.color }
                    GradientStop { position: 1; color: "transparent" }
                }
                PathRectangle {
                    width: tint.width
                    height: tint.height
                    topLeftRadius: tint.topLeftRadius
                    topRightRadius: tint.topRightRadius
                    bottomLeftRadius: tint.bottomLeftRadius
                    bottomRightRadius: tint.bottomRightRadius
                }
            }
        }
    }

    onPressed: mouse => {
        if (!Theme.material || !Theme.spatial)
            return
        ripple.cx = mouse.x
        ripple.cy = mouse.y
        rippleAnimation.restart()
    }

    SequentialAnimation {
        id: rippleAnimation
        PropertyAction { target: ripple; property: "opacity"; value: 0.14 }
        PropertyAction { target: ripple; property: "reach"; value: 0 }
        NumberAnimation {
            target: ripple
            property: "reach"
            to: Math.hypot(stateLayer.width, stateLayer.height) * 1.1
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
