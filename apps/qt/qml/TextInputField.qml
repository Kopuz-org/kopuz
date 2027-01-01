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
    implicitHeight: Math.max(Theme.material ? 56 : 44, Theme.font.normal + 20)
    topLeftRadius: Theme.material ? Theme.corner(4) : Theme.rounding.normal
    topRightRadius: topLeftRadius
    opacity: enabled ? 1 : 0.38
    color: Theme.surfaceContainerHighest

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
        font.pixelSize: Theme.material ? Theme.font.larger : Theme.font.normal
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
        anchors.bottom: parent.bottom
        width: parent.width
        height: input.activeFocus ? 2 : 1
        color: input.activeFocus ? Theme.primaryIndicator : Theme.material ? Theme.m3onSurfaceVariant : Theme.outline
    }
}
