import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Rectangle {
    id: field
    property alias text: input.text
    property string placeholder: Api.t("search")
    property real size: 44
    signal accepted

    function focusInput() { input.forceActiveFocus() }

    implicitHeight: Theme.material ? Math.max(size, 48) : Math.min(size, 36)
    implicitWidth: 320
    radius: Theme.material ? height / 2 : Theme.rounding.small
    color: Theme.material ? (input.activeFocus ? Theme.surfaceContainerHighest : Theme.surfaceContainerHigh) : Theme.surfaceContainerLow
    border.width: Theme.material ? (input.activeFocus ? 2 : 0) : 1
    border.color: input.activeFocus ? Theme.primaryIndicator : Theme.outlineVariant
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

    HoverHandler { id: hover }

    Rectangle {
        anchors.fill: parent
        radius: parent.radius
        color: Theme.m3onSurface
        opacity: Theme.material && hover.hovered && !input.activeFocus ? 0.08 : 0
        Behavior on opacity {
            NumberAnimation {
                duration: Theme.anim.fastEffects
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastEffects
            }
        }
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: Theme.material ? 16 : 14
        anchors.rightMargin: Theme.material ? 8 : 6
        spacing: Theme.material ? 12 : 10

        Icon {
            name: "search"
            size: 20
            color: Theme.material && input.activeFocus ? Theme.primaryIndicator : Theme.m3onSurfaceVariant
        }
        TextField {
            id: input
            Layout.fillWidth: true
            background: null
            color: Theme.m3onSurface
            placeholderText: field.placeholder
            Accessible.name: field.placeholder
            placeholderTextColor: Theme.m3onSurfaceVariant
            selectionColor: Theme.alpha(Theme.primary, 0.4)
            selectedTextColor: Theme.m3onSurface
            font.pixelSize: field.size > 48 ? Theme.font.large : Theme.font.normal
            leftPadding: 0
            rightPadding: 0
            onAccepted: field.accepted()
            Keys.onPressed: event => { if (event.key === Qt.Key_K && (event.modifiers & Qt.ControlModifier)) { event.accepted = true; Nav.paletteRequested("") } }
            Keys.onEscapePressed: {
                text = ""
                focus = false
            }
        }
        IconButton {
            tip: Api.t("clear")
            visible: input.text.length > 0
            icon: "close"
            size: Math.max(20, field.height - (Theme.material ? 12 : 8))
            onClicked: input.text = ""
        }
    }
}
