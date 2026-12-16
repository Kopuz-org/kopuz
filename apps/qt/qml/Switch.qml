pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Controls.Material as M3

Loader {
    id: control
    property bool checked: false
    property string label
    signal toggled(bool value)

    sourceComponent: Theme.material ? expressive : desktop
    Component {
        id: desktop
        Controls.Switch {
            palette.highlight: Theme.primary
            palette.button: Theme.surfaceContainerHigh
            palette.buttonText: Theme.m3onSurface
            checked: control.checked
            Accessible.name: control.label
            onToggled: control.toggled(checked)
        }
    }
    Component {
        id: expressive
        M3.Switch {
            checked: control.checked
            Accessible.name: control.label
            M3.Material.theme: Theme.dark ? M3.Material.Dark : M3.Material.Light
            M3.Material.accent: Theme.primary
            onToggled: control.toggled(checked)
        }
    }
}
