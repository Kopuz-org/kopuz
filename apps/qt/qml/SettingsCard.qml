import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: card
    property string title
    property bool resettable: false
    signal reset()
    property string footer
    default property alias rows: body.data

    Layout.fillWidth: true
    spacing: 8

    RowLayout {
        Layout.fillWidth: true
        Layout.leftMargin: 4
        visible: card.title.length > 0
        AppText {
            Layout.fillWidth: true
            text: card.title
            color: Theme.primary
            font.pixelSize: Theme.font.normal
            font.weight: Font.DemiBold
        }
        TextButton {
            visible: card.resettable
            text: Api.t("reset_home")
            kind: "text"
            height_: 32
            onClicked: card.reset()
        }
    }
    Rectangle {
        Layout.fillWidth: true
        implicitHeight: body.implicitHeight + (Theme.material ? 0 : 8)
        radius: Theme.material ? 0 : Theme.rounding.large
        color: Theme.material ? "transparent" : Theme.surfaceContainerLow
        ColumnLayout {
            id: body
            x: 0
            y: Theme.material ? 0 : 4
            width: parent.width
            spacing: Theme.material ? 2 : 0
        }
    }
    AppText {
        Layout.fillWidth: true
        Layout.leftMargin: 4
        visible: card.footer.length > 0
        text: card.footer
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.smaller
        wrapMode: Text.Wrap
    }
}
