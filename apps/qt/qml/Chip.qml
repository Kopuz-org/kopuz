import QtQuick
import QtQuick.Layouts

/// A Material filter chip; selected, it fills with the secondary container and shows a check.
Item {
    id: chip
    property string text
    property bool selected: false
    /// A leading glyph, shown while the chip is not selected.
    property string icon
    signal clicked

    implicitHeight: 34
    implicitWidth: row.implicitWidth + 28

    Rectangle {
        anchors.fill: parent
        radius: chip.selected && Theme.material ? Theme.rounding.small : height / 2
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
        Behavior on color { ColorAnimation { duration: Theme.anim.small } }

        StateLayer {
            radius: parent.radius
            color: chip.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
            onClicked: chip.clicked()
        }
    }

    RowLayout {
        id: row
        anchors.centerIn: parent
        spacing: 6
        Icon {
            name: "check"
            size: 16
            color: Theme.m3onSecondaryContainer
            visible: chip.selected && Theme.material
        }
        Icon {
            name: chip.icon
            size: 16
            color: Theme.m3onSurfaceVariant
            visible: (!chip.selected || !Theme.material) && chip.icon.length > 0
        }
        Text {
            text: chip.text
            color: chip.selected ? (Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurface) : Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.normal
            font.weight: chip.selected && !Theme.material ? Font.DemiBold : Font.Medium
        }
    }
}
