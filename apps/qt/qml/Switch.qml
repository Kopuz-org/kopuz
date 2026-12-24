pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls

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
            palette.dark: Theme.primary
            palette.midlight: Theme.surfaceContainerHighest
            palette.mid: Theme.outline
            palette.window: checked ? Theme.m3onPrimary : Theme.outline
            opacity: control.enabled ? 1 : 0.38
            checked: control.checked
            Accessible.name: control.label
            Keys.onShortcutOverride: event => event.accepted = event.key === Qt.Key_Space
            onToggled: {
                const next = checked
                checked = Qt.binding(() => control.checked)
                control.toggled(next)
            }
        }
    }
    Component {
        id: expressive
        Item {
            id: toggle
            readonly property bool checked: control.checked
            opacity: control.enabled ? 1 : 0.38
            implicitWidth: 52
            implicitHeight: 32
            activeFocusOnTab: true
            Accessible.role: Accessible.CheckBox
            Accessible.name: control.label
            Accessible.checkable: true
            Accessible.checked: checked
            Accessible.onToggleAction: control.toggled(!control.checked)
            Accessible.onPressAction: control.toggled(!control.checked)
            Keys.onShortcutOverride: event => event.accepted = event.key === Qt.Key_Space || event.key === Qt.Key_Return || event.key === Qt.Key_Enter
            Keys.onPressed: event => {
                if (event.key !== Qt.Key_Space && event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter)
                    return
                event.accepted = true
                if (!event.isAutoRepeat)
                    control.toggled(!control.checked)
            }

            Rectangle {
                anchors.fill: parent
                anchors.margins: -4
                radius: height / 2
                color: "transparent"
                border.width: 2
                border.color: Theme.primaryIndicator
                visible: Desktop.keyboardNavigation && toggle.activeFocus
            }

            Rectangle {
                anchors.fill: parent
                radius: height / 2
                color: toggle.checked ? Theme.primary : Theme.surfaceContainerHighest
                border.width: toggle.checked ? 0 : 2
                border.color: Theme.outline
                Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
            }

            Rectangle {
                id: thumb
                property real size: area.pressed ? 28 : toggle.checked ? 24 : area.containsMouse ? 20 : 16
                width: size
                height: size
                radius: size / 2
                anchors.verticalCenter: parent.verticalCenter
                readonly property bool onRight: toggle.checked !== LayoutMirroring.enabled
                x: onRight ? toggle.width - size - (32 - size) / 2 : (32 - size) / 2
                color: toggle.checked ? Theme.m3onPrimary : Theme.outline
                Behavior on x {
                    NumberAnimation {
                        duration: Theme.anim.fastSpatial
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.fastSpatial
                    }
                }
                Behavior on size {
                    NumberAnimation {
                        duration: Theme.anim.fastSpatial
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.fastSpatial
                    }
                }
                Behavior on color { ColorAnimation { duration: Theme.anim.effects } }

                Icon {
                    anchors.centerIn: parent
                    visible: toggle.checked
                    name: "check"
                    size: 16
                    color: Theme.primary
                }
            }

            MouseArea {
                id: area
                anchors.fill: parent
                enabled: control.enabled
                hoverEnabled: true
                cursorShape: control.enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                onClicked: control.toggled(!control.checked)
            }
        }
    }
}
