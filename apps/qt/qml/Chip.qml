import QtQuick
import QtQuick.Layouts

Item {
    id: chip
    property string text
    property bool selected: false
    property string icon
    signal clicked

    implicitHeight: Math.max(34, Theme.font.normal + 16)
    implicitWidth: row.implicitWidth + 28
    opacity: enabled ? 1 : 0.38

    Rectangle {
        anchors.fill: parent
        radius: !Theme.material ? Theme.corner(height / 2)
            : area.pressed ? Theme.corner(chip.selected ? 12 : 4)
            : chip.selected ? Theme.corner(height / 2) : Theme.corner(8)
        color: chip.selected ? (Theme.material ? Theme.secondaryContainer : Theme.surfaceContainerHigh) : "transparent"
        border.width: chip.selected || !Theme.material ? 0 : 1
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
            radius: parent.radius
            disabled: !chip.enabled
            color: chip.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
            label: chip.text
            Accessible.checkable: true
            Accessible.checked: chip.selected
            onActivated: chip.clicked()
        }
    }

    RowLayout {
        id: row
        anchors.centerIn: parent
        width: Math.min(implicitWidth, Math.max(0, chip.width - 16))
        spacing: 6
        Icon {
            name: "check"
            size: chip.selected && Theme.material ? 16 : 0
            color: Theme.m3onSecondaryContainer
            visible: size > 0
            Behavior on size {
                NumberAnimation {
                    duration: Theme.anim.fastSpatial
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.curve.fastSpatial
                }
            }
        }
        Icon {
            name: chip.icon
            size: 16
            color: Theme.m3onSurfaceVariant
            visible: (!chip.selected || !Theme.material) && chip.icon.length > 0
        }
        AppText {
            Layout.fillWidth: true
            elide: Text.ElideRight
            text: chip.text
            color: chip.selected ? (Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurface) : Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.normal
            font.weight: chip.selected && !Theme.material ? Font.DemiBold : Font.Medium
        }
    }
}
