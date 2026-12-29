import QtQuick
import QtQuick.Layouts

Item {
    id: chip
    property string text
    property bool selected: false
    property string icon
    signal clicked

    // Lets a chip share a row with taller controls while its container keeps the chip height.
    property real rowHeight: 0
    readonly property real chipHeight: Theme.material ? Math.max(32, Theme.font.normal + 12) : Math.max(34, Theme.font.normal + 16)
    implicitHeight: Math.max(chipHeight, rowHeight)
    implicitWidth: row.implicitWidth + (!Theme.material ? 28 : iconSlot.visible ? 24 : 32)
    opacity: enabled ? 1 : 0.38

    Rectangle {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        height: chip.chipHeight
        radius: !Theme.material ? Theme.corner(height / 2)
            : Theme.corner(8)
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
        spacing: Theme.material ? 8 : 6
        Item {
            id: iconSlot
            readonly property bool hasIcon: chip.icon.length > 0
            readonly property bool showCheck: chip.selected && Theme.material
            readonly property real size: Theme.material ? 18 : 16
            implicitWidth: hasIcon || showCheck ? size : 0
            implicitHeight: size
            visible: implicitWidth > 0

            Behavior on implicitWidth {
                enabled: !iconSlot.hasIcon
                NumberAnimation {
                    duration: Theme.anim.effects
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.curve.effects
                }
            }

            Icon {
                anchors.centerIn: parent
                name: "check"
                size: iconSlot.size
                color: Theme.m3onSecondaryContainer
                opacity: iconSlot.showCheck ? 1 : 0
                scale: iconSlot.showCheck ? 1 : 0.6
                visible: opacity > 0
                Behavior on opacity {
                    NumberAnimation {
                        duration: Theme.anim.effects
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.effects
                    }
                }
                Behavior on scale {
                    NumberAnimation {
                        duration: Theme.anim.fastSpatial
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.fastSpatial
                    }
                }
            }
            Icon {
                anchors.centerIn: parent
                name: chip.icon
                size: iconSlot.size
                color: Theme.material ? Theme.primaryIndicator : Theme.m3onSurfaceVariant
                opacity: iconSlot.hasIcon && !iconSlot.showCheck ? 1 : 0
                scale: iconSlot.hasIcon && !iconSlot.showCheck ? 1 : 0.6
                visible: opacity > 0
                Behavior on opacity {
                    NumberAnimation {
                        duration: Theme.anim.effects
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.effects
                    }
                }
                Behavior on scale {
                    NumberAnimation {
                        duration: Theme.anim.fastSpatial
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.fastSpatial
                    }
                }
            }
        }
        AppText {
            Layout.fillWidth: true
            elide: Text.ElideRight
            text: chip.text
            color: chip.selected ? (Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurface) : Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.normal
            font.weight: Theme.weighted(chip.selected && !Theme.material ? Font.DemiBold : Font.Medium, Theme.font.normal)
        }
    }
}
