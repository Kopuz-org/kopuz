pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls

Item {
    id: menuButton
    property string text
    signal clicked()

    implicitWidth: Math.min(280, Math.max(140, loader.item?.implicitWidth ?? 0))
    implicitHeight: Math.max(Theme.toolbarButton, loader.item?.implicitHeight ?? 0)
    opacity: enabled ? 1 : 0.38
    Loader {
        id: loader
        anchors.fill: parent
        sourceComponent: Theme.material ? expressive : Theme.kopuz || Desktop.gnome ? rounded : desktop
    }

    Component {
        id: rounded
        Rectangle {
            objectName: "roundedDropdown"
            implicitHeight: Math.max(34, Theme.font.normal + 16)
            implicitWidth: label.implicitWidth + 46
            radius: Theme.kopuz ? Theme.rounding.normal : 6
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
        id: desktop
        Controls.Button {
            palette.button: Theme.surfaceContainerHigh
            palette.buttonText: Theme.m3onSurface
            palette.highlight: Theme.primaryIndicator
            text: menuButton.text
            Accessible.role: Accessible.ComboBox
            Keys.onShortcutOverride: event => event.accepted = event.key === Qt.Key_Space
            leftPadding: LayoutMirroring.enabled ? 32 : 12
            rightPadding: LayoutMirroring.enabled ? 12 : 32
            contentItem: AppText {
                text: menuButton.text
                color: Theme.m3onSurface
                elide: Text.ElideRight
                verticalAlignment: Text.AlignVCenter
            }
            onClicked: menuButton.clicked()
            Arrow {}
        }
    }
    Component {
        id: expressive
        Rectangle {
            id: surface
            implicitHeight: Math.max(Theme.toolbarButton, Theme.font.normal + 18)
            implicitWidth: textLabel.implicitWidth + 48
            radius: area.pressed ? Theme.rounding.small : Theme.rounding.normal
            color: area.containsMouse ? Theme.surfaceContainerHighest : Theme.surfaceContainerHigh
            border.width: 1
            border.color: area.activeFocus ? Theme.primaryIndicator : Theme.outlineVariant
            Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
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
                label: menuButton.text
                role: Accessible.ComboBox
                onActivated: menuButton.clicked()
            }
            AppText {
                id: textLabel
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
    component Arrow: Icon {
        anchors.verticalCenter: parent.verticalCenter
        anchors.right: parent.right
        anchors.rightMargin: 10
        name: "expand_more"
        size: 18
        color: Theme.m3onSurfaceVariant
    }
}
