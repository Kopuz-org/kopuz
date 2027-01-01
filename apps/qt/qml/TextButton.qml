import QtQuick
import QtQuick.Layouts

Item {
    id: button
    property string text
    property string icon
    property string kind: "filled"
    property bool disabled: false
    property bool connected: false
    property bool first: false
    property bool last: false
    property bool toggle: false
    property bool checked: false
    property real height_: Theme.material ? 40 : 36
    property color filledColor: Theme.material || Theme.system ? Theme.primary : Theme.m3onSurface
    property color textColor: "transparent"
    readonly property bool off: disabled || !enabled
    readonly property color content: {
        if (off)
            return Theme.m3onSurface
        if (textColor.a > 0)
            return textColor
        if (!Theme.material && !Theme.system)
            return kind === "filled" ? Theme.surface : kind === "text" ? Theme.primaryText : Theme.m3onSurface
        if (toggle && Theme.material) {
            if (kind === "filled")
                return checked ? Theme.m3onPrimary : Theme.m3onSurfaceVariant
            if (kind === "tonal")
                return checked ? Theme.m3onSecondary : Theme.m3onSecondaryContainer
            if (kind === "outlined" && checked)
                return Theme.inverseOnSurface
        }
        if (Theme.material && kind === "outlined")
            return Theme.m3onSurfaceVariant
        return kind === "filled" ? Theme.m3onPrimary : kind === "tonal" ? Theme.m3onSecondaryContainer : Theme.primaryText
    }

    signal clicked

    implicitHeight: Math.max(height_, Theme.font.normal + 14)
    implicitWidth: row.implicitWidth + (Theme.material ? 32 : icon ? 40 : 48)
    opacity: off ? 0.38 : 1

    Rectangle {
        id: shape
        objectName: "textButtonSurface"
        anchors.fill: parent
        readonly property real round: Theme.corner(height / 2)
        readonly property real pressedRadius: Theme.pressedCorner(height)
        readonly property real checkedRadius: Theme.selectedCorner(height)
        readonly property bool startEdge: button.LayoutMirroring.enabled ? button.last : button.first
        readonly property bool endEdge: button.LayoutMirroring.enabled ? button.first : button.last
        property real join: area.pressed ? Theme.corner(4) : (button.toggle && button.checked ? round : Theme.corner(8))
        radius: Theme.kopuz ? Theme.rounding.normal
            : !Theme.material ? round
            : area.pressed ? pressedRadius
            : (button.toggle && button.checked && !button.connected ? checkedRadius : round)
        topLeftRadius: button.connected && Theme.material ? (startEdge ? (area.pressed ? pressedRadius : round) : join) : radius
        bottomLeftRadius: topLeftRadius
        topRightRadius: button.connected && Theme.material ? (endEdge ? (area.pressed ? pressedRadius : round) : join) : radius
        bottomRightRadius: topRightRadius
        color: {
            if (button.off && (button.kind === "filled" || button.kind === "tonal"))
                return Theme.alpha(Theme.m3onSurface, Theme.material ? 0.26 : 0.32)
            if (!Theme.material && !Theme.system)
                return button.kind === "filled" ? button.filledColor : button.kind === "tonal" ? Theme.alpha(Theme.m3onSurface, 0.1) : "transparent"
            if (button.toggle && Theme.material) {
                if (button.kind === "filled")
                    return button.checked ? button.filledColor : Theme.surfaceContainer
                if (button.kind === "tonal")
                    return button.checked ? Theme.secondary : Theme.secondaryContainer
                if (button.kind === "outlined" && button.checked)
                    return Theme.inverseSurface
            }
            return button.kind === "filled" ? button.filledColor : button.kind === "tonal" ? Theme.secondaryContainer : "transparent"
        }
        border.width: button.kind === "outlined" && !(button.toggle && button.checked && Theme.material) ? 1 : 0
        border.color: Theme.material ? Theme.outlineVariant : Theme.alpha(Theme.m3onSurface, 0.18)

        Behavior on radius {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }
        Behavior on join {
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
            color: button.content
            disabled: button.off
            label: button.text
            Accessible.checkable: button.toggle
            Accessible.checked: button.checked
            onActivated: button.clicked()
        }
    }

    RowLayout {
        id: row
        anchors.centerIn: parent
        width: Math.min(implicitWidth, Math.max(0, button.width - 16))
        spacing: 8

        Icon {
            visible: button.icon.length > 0
            name: button.icon
            filled: !button.toggle || button.checked
            size: Theme.material ? 20 : 18
            color: button.content
        }
        AppText {
            Layout.fillWidth: true
            elide: Text.ElideRight
            text: button.text
            color: button.content
            font.pixelSize: Theme.font.normal
            font.weight: Theme.material ? Font.Medium : Font.DemiBold
        }
    }
}
