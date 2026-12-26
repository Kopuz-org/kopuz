import QtQuick

Item {
    id: button
    property string icon
    property string kind: "standard"
    property real size: 40
    property real iconSize: Math.round(size * 0.5)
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
    property color iconColor: {
        if (connected)
            return checked ? Theme.m3onPrimary : Theme.m3onSurface
        if (kind === "filled")
            return toggle && !checked ? Theme.m3onSurfaceVariant : Theme.m3onPrimary
        if (kind === "tonal")
            return toggle && checked ? Theme.m3onSecondary : Theme.m3onSecondaryContainer
        if (toggle && checked)
            return Theme.material ? Theme.m3onSecondaryContainer : Theme.primaryText
        return ink
    }

    signal clicked

    implicitWidth: size
    implicitHeight: size
    opacity: enabled && !disabled ? 1 : 0.38

    readonly property real squared: Math.min(width, height) * 0.3
    readonly property real round: Math.min(width, height) / 2

    Rectangle {
        id: shape
        anchors.fill: parent
        radius: !Theme.material ? Theme.corner(button.round) : area.pressed ? button.squared : (button.toggle && button.checked ? button.squared : button.round)
        property real join: area.pressed ? 10 : button.checked ? button.round : 5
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
            if (button.connected)
                return button.checked ? Theme.primary : Theme.surfaceContainerHighest
            if (button.kind === "filled")
                return button.toggle && !button.checked ? Theme.surfaceContainerHighest : button.filledColor
            if (button.kind === "tonal")
                return button.toggle && button.checked ? Theme.secondary : Theme.secondaryContainer
            return button.toggle && button.checked && Theme.material ? Theme.secondaryContainer : "transparent"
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
        svgPath: Icons.paths[button.icon] || (button.icon === "menu_open" ? "M3 18h13v-2H3v2zm0-5h10v-2H3v2zm0-7v2h13V6H3zm18 9.59L17.42 12 21 8.41 19.59 7l-5 5 5 5L21 15.59z" : "")
        size: button.iconSize
        color: button.iconColor
        scale: Theme.spatial && area.pressed ? 0.96 : 1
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
