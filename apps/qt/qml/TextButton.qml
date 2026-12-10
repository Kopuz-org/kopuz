import QtQuick
import QtQuick.Layouts

/// A button with a label and an optional leading icon: filled, tonal, outlined or text. Under
/// Material it is the Material 3 button; the Kopuz look draws filled as the inverted pill, tonal
/// as a soft wash and outlined as a hairline, all in bold type.
Item {
    id: button
    property string text
    property string icon
    property string kind: "filled"
    property bool disabled: false
    property real height_: Theme.material ? 40 : 36
    readonly property color content: {
        if (!Theme.material)
            return kind === "filled" ? Theme.surface : kind === "text" ? Theme.primary : Theme.m3onSurface
        return kind === "filled" ? Theme.m3onPrimary : kind === "tonal" ? Theme.m3onSecondaryContainer : Theme.primary
    }

    signal clicked

    implicitHeight: height_
    implicitWidth: row.implicitWidth + (icon ? 40 : 48)
    opacity: disabled ? 0.38 : 1

    Rectangle {
        id: shape
        anchors.fill: parent
        radius: area.pressed && Theme.material ? height / 4 : height / 2
        color: {
            if (!Theme.material)
                return button.kind === "filled" ? Theme.m3onSurface : button.kind === "tonal" ? Theme.alpha(Theme.m3onSurface, 0.1) : "transparent"
            return button.kind === "filled" ? Theme.primary : button.kind === "tonal" ? Theme.secondaryContainer : "transparent"
        }
        border.width: button.kind === "outlined" ? 1 : 0
        border.color: Theme.material ? Theme.outlineVariant : Theme.alpha(Theme.m3onSurface, 0.18)

        Behavior on radius {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }

        StateLayer {
            id: area
            radius: shape.radius
            color: button.content
            disabled: button.disabled
            onClicked: button.clicked()
        }
    }

    RowLayout {
        id: row
        anchors.centerIn: parent
        spacing: 8

        Icon {
            visible: button.icon.length > 0
            name: button.icon
            size: 18
            color: button.content
        }
        Text {
            text: button.text
            color: button.content
            font.pixelSize: Theme.font.normal
            font.weight: Theme.material ? Font.DemiBold : Font.Bold
        }
    }
}
