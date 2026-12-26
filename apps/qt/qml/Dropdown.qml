pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: menuButton
    property string text
    property bool expanded: false
    signal clicked()

    implicitWidth: Math.min(280, Math.max(140, loader.item?.implicitWidth ?? 0))
    implicitHeight: Math.max(Theme.toolbarButton, loader.item?.implicitHeight ?? 0)
    opacity: enabled ? 1 : 0.38
    Loader {
        id: loader
        anchors.fill: parent
        sourceComponent: Theme.material ? expressive : rounded
    }

    Component {
        id: rounded
        Rectangle {
            objectName: "roundedDropdown"
            implicitHeight: Math.max(34, Theme.font.normal + 16)
            implicitWidth: label.implicitWidth + 46
            radius: Theme.kopuz || !Desktop.gnome ? Theme.rounding.normal : 6
            color: Theme.surfaceContainerHigh
            StateLayer {
                radius: parent.radius
                disabled: !menuButton.enabled
                role: Accessible.ComboBox
                label: menuButton.text
                onActivated: menuButton.clicked()
            }
            AppText {
                id: label
                anchors.verticalCenter: parent.verticalCenter
                anchors.left: parent.left
                anchors.leftMargin: 14
                width: Math.max(0, parent.width - 46)
                text: menuButton.text
                elide: Text.ElideRight
                font.weight: Font.Medium
                color: Theme.m3onSurface
            }
            Arrow {}
        }
    }

    Component {
        id: expressive
        Rectangle {
            id: surface
            implicitHeight: Math.max(Theme.toolbarButton, Theme.font.normal + 18)
            implicitWidth: textLabel.implicitWidth + 52
            radius: area.pressed ? Theme.corner(10) : menuButton.expanded ? Theme.corner(12) : Theme.corner(height / 2)
            color: menuButton.expanded ? Theme.secondaryContainer : area.containsMouse ? Theme.surfaceContainerHighest : Theme.surfaceContainerHigh
            border.width: menuButton.expanded ? 0 : 1
            border.color: area.activeFocus ? Theme.primaryIndicator : Theme.outlineVariant
            Behavior on color {
                ColorAnimation {
                    duration: Theme.anim.effects
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.curve.effects
                }
            }
            Behavior on border.color {
                ColorAnimation {
                    duration: Theme.anim.effects
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.curve.effects
                }
            }
            Behavior on radius {
                NumberAnimation {
                    duration: Theme.anim.fastSpatial
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.curve.fastSpatial
                }
            }
            StateLayer {
                id: area
                radius: surface.radius
                disabled: !menuButton.enabled
                color: menuButton.expanded ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                label: menuButton.text
                role: Accessible.ComboBox
                onActivated: menuButton.clicked()
            }
            AppText {
                id: textLabel
                anchors.verticalCenter: parent.verticalCenter
                anchors.left: parent.left
                anchors.leftMargin: 16
                width: Math.max(0, parent.width - 48)
                text: menuButton.text
                elide: Text.ElideRight
                font.weight: Font.Medium
                color: menuButton.expanded ? Theme.m3onSecondaryContainer : Theme.m3onSurface
            }
            Arrow {
                anchors.rightMargin: 12
                color: menuButton.expanded ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                rotation: menuButton.expanded ? 180 : area.pressed ? 20 : 0
                Behavior on rotation {
                    NumberAnimation {
                        duration: Theme.anim.fastSpatial
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.fastSpatial
                    }
                }
            }
        }
    }
    component Arrow: Icon {
        anchors.verticalCenter: parent.verticalCenter
        anchors.right: parent.right
        anchors.rightMargin: 10
        name: "expand_more"
        size: 18
        color: Theme.m3onSurfaceVariant
    }
}
