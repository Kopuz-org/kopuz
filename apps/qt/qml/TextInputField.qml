import QtQuick
import QtQuick.Controls.Basic

Rectangle {
    id: field
    property alias text: input.text
    property alias validator: input.validator
    property alias inputMethodHints: input.inputMethodHints
    property string accessibleName: placeholder
    property string placeholder
    property bool secret: false
    signal accepted(string value)
    signal committed(string value)
    signal edited(string value)

    function focusInput() { input.forceActiveFocus() }

    implicitWidth: 240
    implicitHeight: Math.max(Theme.material ? 48 : 44, Theme.font.normal + 20)
    radius: Theme.material ? Theme.corner(12) : Theme.rounding.small
    topLeftRadius: Theme.material ? Theme.corner(12) : Theme.rounding.normal
    topRightRadius: topLeftRadius
    bottomLeftRadius: Theme.material ? Theme.corner(12) : 0
    bottomRightRadius: bottomLeftRadius
    opacity: enabled ? 1 : 0.38
    color: Theme.material ? (input.activeFocus ? Theme.surfaceContainerHighest : Theme.surfaceContainerHigh) : Theme.surfaceContainerHighest
    border.width: Theme.material ? (input.activeFocus ? 2 : 1) : 0
    border.color: input.activeFocus ? Theme.primaryIndicator : Theme.outline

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

    TextField {
        id: input
        anchors.fill: parent
        anchors.leftMargin: Theme.material ? 16 : 12
        anchors.rightMargin: Theme.material ? 16 : 12
        background: null
        color: Theme.m3onSurface
        Accessible.name: field.accessibleName
        placeholderText: field.placeholder
        placeholderTextColor: Theme.m3onSurfaceVariant
        selectionColor: Theme.alpha(Theme.primary, 0.4)
        selectedTextColor: Theme.m3onSurface
        font.family: Theme.interfaceFont
        font.pixelSize: Theme.font.normal
        echoMode: field.secret ? TextInput.Password : TextInput.Normal
        leftPadding: 0
        rightPadding: 0
        verticalAlignment: TextInput.AlignVCenter
        onAccepted: field.accepted(text)
        onEditingFinished: field.committed(text)
        onTextEdited: field.edited(text)
        Keys.onPressed: event => { if (event.key === Qt.Key_K && (event.modifiers & Qt.ControlModifier)) { event.accepted = true; Nav.paletteRequested("") } }
    }

    Rectangle {
        visible: !Theme.material
        anchors.bottom: parent.bottom
        width: parent.width
        height: input.activeFocus ? 2 : 1
        color: input.activeFocus ? Theme.primaryIndicator : Theme.outline
    }
}
