import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

/// A Material search bar: a full pill with a search icon and a clear button.
Rectangle {
    id: field
    property alias text: input.text
    property string placeholder: qsTr("Search")
    property real size: 44
    signal accepted

    function focusInput() { input.forceActiveFocus() }

    implicitHeight: size
    implicitWidth: 320
    radius: size / 2
    color: input.activeFocus ? Theme.surfaceContainerHighest : Theme.surfaceContainerHigh
    border.width: input.activeFocus ? 2 : 0
    border.color: Theme.primary
    Behavior on color { ColorAnimation { duration: Theme.anim.small } }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 14
        anchors.rightMargin: 6
        spacing: 10

        Icon {
            name: "search"
            size: 20
            color: Theme.m3onSurfaceVariant
        }
        TextField {
            id: input
            Layout.fillWidth: true
            background: null
            color: Theme.m3onSurface
            placeholderText: field.placeholder
            placeholderTextColor: Theme.m3onSurfaceVariant
            selectionColor: Theme.alpha(Theme.primary, 0.4)
            selectedTextColor: Theme.m3onSurface
            font.pixelSize: field.size > 48 ? Theme.font.large : Theme.font.normal
            leftPadding: 0
            rightPadding: 0
            onAccepted: field.accepted()
            Keys.onEscapePressed: {
                text = ""
                focus = false
            }
        }
        IconButton {
            visible: input.text.length > 0
            icon: "close"
            size: field.size - 12
            onClicked: input.text = ""
        }
    }
}
