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

    implicitHeight: Theme.material ? size : Math.min(size, 36)
    implicitWidth: 320
    radius: Theme.material ? height / 2 : Theme.rounding.small
    color: Theme.material ? (input.activeFocus ? Theme.surfaceContainerHighest : Theme.surfaceContainerHigh) : Theme.surfaceContainerLow
    border.width: Theme.material ? (input.activeFocus ? 2 : 0) : 1
    border.color: Theme.material || input.activeFocus ? Theme.primaryIndicator : Theme.outlineVariant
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
            size: Math.max(20, field.height - 8)
            onClicked: input.text = ""
        }
    }
}
