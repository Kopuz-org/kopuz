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
    property bool swallowClick: false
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
        if (mouse.button === Qt.LeftButton) {
            if (stateLayer.swallowClick) {
                stateLayer.swallowClick = false
                return
            }
            stateLayer.activated()
        } else if (mouse.button === Qt.RightButton)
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
        if (!event.isAutoRepeat) {
            stateLayer.triggerRipple(stateLayer.width / 2, stateLayer.height / 2, false)
            stateLayer.activated()
        }
    }
    function isPress(event) {
        return Nav.plain(event) &&
            ((event.key === Qt.Key_Space && role !== Accessible.PageTab) || event.key === Qt.Key_Return || event.key === Qt.Key_Enter)
    }
    function triggerRipple(x, y, hold) {
        if (!Theme.material || !Theme.spatial)
            return
        ripple.held = hold
        ripple.cx = x
        ripple.cy = y
        rippleFade.stop()
        rippleExpand.restart()
    }
    function releaseRipple() {
        ripple.held = false
        if (!rippleExpand.running && ripple.opacity > 0)
            rippleFade.restart()
    }
    onEnabledChanged: if (!enabled) {
        ripple.held = false
        rippleExpand.stop()
        rippleFade.stop()
        ripple.opacity = 0
    }
    onVisibleChanged: if (!visible) {
        ripple.held = false
        rippleExpand.stop()
        rippleFade.stop()
        ripple.opacity = 0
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
        opacity: {
            if (stateLayer.pressed)
                return Theme.material && Theme.spatial ? 0 : 0.10
            if (stateLayer.focusVisible)
                return 0.10
            return stateLayer.containsMouse ? 0.08 : 0
        }

        Behavior on opacity {
            NumberAnimation {
                duration: Theme.anim.fastEffects
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastEffects
            }
        }
    }

    Loader {
        id: ripple
        anchors.fill: parent
        property real cx: 0
        property real cy: 0
        property real reach: 0
        property bool held: false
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
                    GradientStop { position: 0; color: stateLayer.color }
                    GradientStop { position: 0.78; color: stateLayer.color }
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
        stateLayer.swallowClick = mouse.button === Qt.LeftButton && Nav.dismissedMenuFor(stateLayer)
        if (!stateLayer.swallowClick)
            stateLayer.triggerRipple(mouse.x, mouse.y, true)
    }
    onReleased: stateLayer.releaseRipple()
    onCanceled: {
        stateLayer.swallowClick = false
        stateLayer.releaseRipple()
    }

    ParallelAnimation {
        id: rippleExpand
        NumberAnimation {
            target: ripple
            property: "opacity"
            from: 0.04
            to: 0.10
            duration: Math.min(80, Theme.anim.fastEffects)
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.curve.fastEffects
        }
        NumberAnimation {
            target: ripple
            property: "reach"
            from: Math.max(8, Math.min(stateLayer.width, stateLayer.height) * 0.15)
            to: Math.hypot(stateLayer.width, stateLayer.height) * 1.25
            duration: Theme.anim.effects
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.curve.standardDecel
        }
        onFinished: if (!ripple.held) rippleFade.restart()
    }

    NumberAnimation {
        id: rippleFade
        target: ripple
        property: "opacity"
        to: 0
        duration: Theme.anim.effects
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.curve.effects
    }
}
