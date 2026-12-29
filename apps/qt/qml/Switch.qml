pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic as Controls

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
            readonly property bool focusVisible: Desktop.keyboardNavigation && toggle.activeFocus
            implicitWidth: 52
            implicitHeight: 32
            activeFocusOnTab: control.enabled
            Accessible.role: Accessible.CheckBox
            Accessible.name: control.label
            Accessible.checkable: true
            Accessible.checked: checked
            Accessible.onToggleAction: if (control.enabled) control.toggled(!control.checked)
            Accessible.onPressAction: if (control.enabled) control.toggled(!control.checked)
            Keys.onShortcutOverride: event => event.accepted = event.key === Qt.Key_Space || event.key === Qt.Key_Return || event.key === Qt.Key_Enter
            Keys.onPressed: event => {
                if (event.key !== Qt.Key_Space && event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter)
                    return
                event.accepted = true
                if (control.enabled && !event.isAutoRepeat)
                    control.toggled(!control.checked)
            }

            Rectangle {
                anchors.fill: parent
                anchors.margins: -4
                radius: height / 2
                color: "transparent"
                border.width: 2
                border.color: Theme.primaryIndicator
                visible: toggle.focusVisible
            }

            Rectangle {
                anchors.fill: parent
                radius: height / 2
                color: !control.enabled ? Theme.alpha(toggle.checked ? Theme.m3onSurface : Theme.surfaceContainerHighest, 0.12)
                    : toggle.checked ? Theme.primary : Theme.surfaceContainerHighest
                border.width: toggle.checked ? 0 : 2
                border.color: control.enabled ? Theme.outline : Theme.alpha(Theme.m3onSurface, 0.12)
                Behavior on color {
                    ColorAnimation {
                        duration: Theme.anim.effects
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.effects
                    }
                }
            }

            Rectangle {
                id: halo
                width: 40
                height: 40
                radius: 20
                x: thumb.x + thumb.width / 2 - width / 2
                anchors.verticalCenter: parent.verticalCenter
                color: toggle.checked ? Theme.primary : Theme.m3onSurface
                opacity: !control.enabled ? 0 : area.pressed ? 0.10 : toggle.focusVisible ? 0.10 : area.containsMouse ? 0.08 : 0
                scale: area.pressed || toggle.focusVisible || area.containsMouse ? 1 : 0.72
                Behavior on opacity {
                    NumberAnimation {
                        duration: Theme.anim.fastEffects
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.fastEffects
                    }
                }
                Behavior on scale {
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
            }

            Rectangle {
                id: thumb
                property real size: area.pressed ? 28 : 24
                width: size
                height: size
                radius: size / 2
                anchors.verticalCenter: parent.verticalCenter
                readonly property bool onRight: toggle.checked !== LayoutMirroring.enabled
                x: onRight ? toggle.width - size - (32 - size) / 2 : (32 - size) / 2
                readonly property bool active: area.pressed || area.containsMouse || toggle.focusVisible
                color: !control.enabled ? (toggle.checked ? Theme.surface : Theme.alpha(Theme.m3onSurface, 0.38))
                    : toggle.checked ? (active ? Theme.primaryContainer : Theme.m3onPrimary)
                    : active ? Theme.m3onSurfaceVariant : Theme.outline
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
                Behavior on color {
                    ColorAnimation {
                        duration: Theme.anim.effects
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.effects
                    }
                }

                Icon {
                    anchors.centerIn: parent
                    name: toggle.checked ? "check" : "close"
                    size: 16
                    opacity: control.enabled ? 1 : 0.38
                    color: !toggle.checked ? Theme.surfaceContainerHighest : !control.enabled ? Theme.m3onSurface
                        : thumb.active ? Theme.m3onPrimaryContainer : Theme.readable(Theme.m3onPrimaryContainer, Theme.m3onPrimary, 3)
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
