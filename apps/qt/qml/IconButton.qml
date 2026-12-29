import QtQuick

Item {
    id: button
    property string icon
    property string kind: "standard"
    property real size: 40
    property real iconSize: !Theme.material ? Math.round(size * 0.5) : size >= 96 ? 32 : size >= 40 ? 24 : Math.round(size * 0.625)
    property bool toggle: false
    property bool connected: false
    property bool first: false
    property bool last: false
    property bool checked: false
    property bool disabled: false
    property string tip
    readonly property bool containsMouse: area.containsMouse
    readonly property bool focused: area.activeFocus
    property bool focusable: true
    readonly property bool dot: !Theme.material && toggle && checked
    property color filledColor: Theme.primary
    property color ink: Theme.m3onSurfaceVariant
    readonly property bool off: disabled || !enabled
    property color iconColor: {
        if (Theme.material && off)
            return Theme.m3onSurface
        if (connected)
            return checked ? Theme.m3onPrimary : Theme.material ? Theme.m3onSurfaceVariant : Theme.m3onSurface
        if (kind === "filled")
            return toggle && !checked ? Theme.m3onSurfaceVariant : Theme.m3onPrimary
        if (kind === "tonal")
            return toggle && checked ? Theme.m3onSecondary : Theme.m3onSecondaryContainer
        if (toggle && checked)
            return Theme.material && kind === "outlined" ? Theme.inverseOnSurface : Theme.primaryText
        return ink
    }

    signal clicked

    implicitWidth: size
    implicitHeight: size
    opacity: off ? 0.38 : 1

    readonly property real round: Math.min(width, height) / 2

    Rectangle {
        id: shape
        anchors.fill: parent
        radius: !Theme.material ? Theme.corner(button.round) : area.pressed ? Theme.pressedCorner(button.size) : (button.toggle && button.checked ? Theme.selectedCorner(button.size) : button.round)
        property real join: area.pressed ? 4 : button.checked ? button.round : 8
        topLeftRadius: button.connected ? ((button.LayoutMirroring.enabled ? button.last : button.first) ? button.round : join) : radius
        bottomLeftRadius: topLeftRadius
        topRightRadius: button.connected ? ((button.LayoutMirroring.enabled ? button.first : button.last) ? button.round : join) : radius
        bottomRightRadius: topRightRadius
        Behavior on join {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }
        color: {
            if (Theme.material && button.off && (button.connected || button.kind === "filled" || button.kind === "tonal"))
                return Theme.alpha(Theme.m3onSurface, 0.26)
            if (button.connected)
                return button.checked ? Theme.primary : Theme.material ? Theme.surfaceContainer : Theme.surfaceContainerHighest
            if (button.kind === "filled")
                return button.toggle && !button.checked ? (Theme.material ? Theme.surfaceContainer : Theme.surfaceContainerHighest) : button.filledColor
            if (button.kind === "tonal")
                return button.toggle && button.checked ? Theme.secondary : Theme.secondaryContainer
            return button.toggle && button.checked && Theme.material && button.kind === "outlined" ? Theme.inverseSurface : "transparent"
        }
        border.width: button.kind === "outlined" && !(button.toggle && button.checked) ? 1 : 0
        border.color: Theme.outlineVariant

        Behavior on radius {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }
        Behavior on color {
            ColorAnimation {
                duration: Theme.anim.effects
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.effects
            }
        }

        StateLayer {
            id: area
            radius: shape.radius
            color: button.iconColor
            disabled: button.disabled || !button.enabled
            label: button.tip
            focusable: button.focusable
            Accessible.checkable: button.toggle
            Accessible.checked: button.checked
            onActivated: button.clicked()
        }
    }

    Icon {
        id: glyph
        anchors.centerIn: parent
        name: button.icon
        filled: !button.toggle || button.checked
        size: button.iconSize
        color: button.iconColor
        scale: !Theme.material && Theme.spatial && area.pressed ? 0.96 : 1
        transform: Scale {
            origin.x: glyph.width / 2
            xScale: button.LayoutMirroring.enabled && button.icon === "menu_open" ? -1 : 1
        }

        Behavior on scale {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }
    }

    Tooltip {
        text: button.tip
        shown: (area.containsMouse || area.activeFocus) && !area.pressed && button.tip.length > 0
    }

    Rectangle {
        visible: button.dot
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: Math.max(1, (button.height - button.iconSize) / 2 - 7)
        width: 4
        height: 4
        radius: 2
        color: Theme.primaryIndicator
    }
}
