import QtQuick

/// A Material 3 Expressive icon button. `kind` is standard, filled, tonal or outlined. Pressed,
/// the round shape squeezes toward a rounded square; a toggle that is on stays square, the way
/// Expressive marks a selected button by its shape.
Item {
    id: button
    property string icon
    property string kind: "standard"
    property real size: 40
    property real iconSize: Math.round(size * 0.5)
    property bool toggle: false
    property bool checked: false
    property bool disabled: false
    property string tip
    /// The Kopuz look marks a toggle that is on with a small accent dot under its glyph.
    readonly property bool dot: !Theme.material && toggle && checked
    property color iconColor: {
        if (kind === "filled")
            return toggle && !checked ? Theme.m3onSurfaceVariant : Theme.m3onPrimary
        if (kind === "tonal")
            return toggle && checked ? Theme.m3onSecondary : Theme.m3onSecondaryContainer
        if (toggle && checked)
            return Theme.material ? Theme.m3onSecondaryContainer : Theme.primary
        return Theme.m3onSurfaceVariant
    }

    signal clicked

    implicitWidth: size
    implicitHeight: size
    opacity: disabled ? 0.38 : 1

    readonly property real squared: Math.min(width, height) * 0.3
    readonly property real round: Math.min(width, height) / 2

    Rectangle {
        id: shape
        anchors.fill: parent
        radius: !Theme.material ? button.round : area.pressed ? button.squared : (button.toggle && button.checked ? button.squared : button.round)
        color: {
            if (button.kind === "filled")
                return button.toggle && !button.checked ? Theme.surfaceContainerHighest : Theme.primary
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
            }
        }

        StateLayer {
            id: area
            radius: shape.radius
            color: button.iconColor
            disabled: button.disabled
            onClicked: button.clicked()
        }
    }

    Icon {
        anchors.centerIn: parent
        name: button.icon
        size: button.iconSize
        color: button.iconColor
        scale: area.pressed ? 0.88 : 1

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
        shown: area.containsMouse && button.tip.length > 0
    }

    Rectangle {
        visible: button.dot
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: Math.max(1, (button.height - button.iconSize) / 2 - 7)
        width: 4
        height: 4
        radius: 2
        color: Theme.primary
    }
}
