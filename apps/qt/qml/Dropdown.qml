pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Controls.Material as M3

Item {
    id: menuButton
    property string text
    signal clicked()

    implicitWidth: Math.min(280, Math.max(140, loader.item?.implicitWidth ?? 0))
    implicitHeight: Math.max(Theme.toolbarButton, loader.item?.implicitHeight ?? 0)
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
            rightPadding: 32
            onClicked: menuButton.clicked()
            Arrow {}
        }
    }
    Component {
        id: expressive
        M3.Button {
            text: menuButton.text
            rightPadding: 32
            font.capitalization: Font.MixedCase
            M3.Material.theme: Theme.dark ? M3.Material.Dark : M3.Material.Light
            M3.Material.background: Theme.surfaceContainerHigh
            M3.Material.foreground: Theme.m3onSurface
            onClicked: menuButton.clicked()
            Arrow {}
        }
    }
    component Arrow: Icon {
        anchors.verticalCenter: parent.verticalCenter
        anchors.right: parent.right
        anchors.rightMargin: 8
        name: "expand_more"
        size: 18
        color: Theme.m3onSurfaceVariant
    }
}
