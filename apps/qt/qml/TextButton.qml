import QtQuick
import QtQuick.Layouts

/// A Material 3 button with a label and an optional leading icon: filled, tonal, outlined or text.
Item {
    id: button
    property string text
    property string icon
    property string kind: "filled"
    property bool disabled: false
    property real height_: 40
    readonly property color content: kind === "filled" ? Theme.m3onPrimary : kind === "tonal" ? Theme.m3onSecondaryContainer : Theme.primary

    signal clicked

    implicitHeight: height_
    implicitWidth: row.implicitWidth + (icon ? 40 : 48)
    opacity: disabled ? 0.38 : 1

    Rectangle {
        id: shape
        anchors.fill: parent
        radius: area.pressed ? height / 4 : height / 2
        color: button.kind === "filled" ? Theme.primary : button.kind === "tonal" ? Theme.secondaryContainer : "transparent"
        border.width: button.kind === "outlined" ? 1 : 0
        border.color: Theme.outlineVariant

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
            font.weight: Font.DemiBold
        }
    }
}
