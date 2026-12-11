import QtQuick
import QtQuick.Controls.Basic

/// A Material filled text field: a tonal box with an underline that thickens into the primary
/// color while typing. It reports its text when Return is pressed or focus leaves it.
Rectangle {
    id: field
    property alias text: input.text
    property string placeholder
    property bool secret: false
    signal committed(string value)
    signal edited(string value)

    function focusInput() { input.forceActiveFocus() }

    implicitWidth: 240
    implicitHeight: 44
    radius: 4
    topLeftRadius: 10
    topRightRadius: 10
    color: Theme.surfaceContainerHighest

    TextField {
        id: input
        anchors.fill: parent
        anchors.leftMargin: 12
        anchors.rightMargin: 12
        background: null
        color: Theme.m3onSurface
        placeholderText: field.placeholder
        placeholderTextColor: Theme.m3onSurfaceVariant
        selectionColor: Theme.alpha(Theme.primary, 0.4)
        selectedTextColor: Theme.m3onSurface
        font.pixelSize: Theme.font.normal
        echoMode: field.secret ? TextInput.Password : TextInput.Normal
        leftPadding: 0
        rightPadding: 0
        verticalAlignment: TextInput.AlignVCenter
        onAccepted: field.committed(text)
        onEditingFinished: field.committed(text)
        onTextEdited: field.edited(text)
    }

    Rectangle {
        anchors.bottom: parent.bottom
        width: parent.width
        height: input.activeFocus ? 2 : 1
        color: input.activeFocus ? Theme.primary : Theme.outline
    }
}
