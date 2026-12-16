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
            color: Theme.primaryText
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
        implicitHeight: body.implicitHeight + 8
        radius: Theme.rounding.large
        color: Theme.surfaceContainerLow
        ColumnLayout {
            id: body
            x: 0
            y: 4
            width: parent.width
            spacing: 0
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
