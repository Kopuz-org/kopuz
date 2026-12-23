import QtQuick
import QtQuick.Layouts

Item {
    id: button
    property string text
    property string icon
    property string kind: "filled"
    property bool disabled: false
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
        return kind === "filled" ? Theme.m3onPrimary : kind === "tonal" ? Theme.m3onSecondaryContainer : Theme.primaryText
    }

    signal clicked

    implicitHeight: Math.max(height_, Theme.font.normal + 14)
    implicitWidth: row.implicitWidth + (icon ? 40 : 48)
    opacity: off ? 0.38 : 1

    Rectangle {
        id: shape
        objectName: "textButtonSurface"
        anchors.fill: parent
        radius: Theme.kopuz ? Theme.rounding.normal : Theme.corner(area.pressed && Theme.material ? height / 4 : height / 2)
        color: {
            // 12% of the content color once the 38% button opacity applies.
            if (button.off && (button.kind === "filled" || button.kind === "tonal"))
                return Theme.alpha(Theme.m3onSurface, 0.32)
            if (!Theme.material && !Theme.system)
                return button.kind === "filled" ? button.filledColor : button.kind === "tonal" ? Theme.alpha(Theme.m3onSurface, 0.1) : "transparent"
            return button.kind === "filled" ? button.filledColor : button.kind === "tonal" ? Theme.secondaryContainer : "transparent"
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
            disabled: button.off
            label: button.text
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
            size: 18
            color: button.content
        }
        AppText {
            Layout.fillWidth: true
            elide: Text.ElideRight
            text: button.text
            color: button.content
            font.pixelSize: Theme.font.normal
            font.weight: Font.DemiBold
        }
    }
}
