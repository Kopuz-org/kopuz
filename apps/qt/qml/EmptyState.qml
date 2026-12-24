import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: empty
    property string icon: "note"
    property string title
    property string detail
    property string actionLabel: error ? Api.t("retry_now") : ""
    property bool error: false
    signal action()

    Accessible.role: error ? Accessible.AlertMessage : Accessible.StaticText
    Accessible.name: [title, detail].filter(Boolean).join(". ")
    spacing: Theme.spacing.smaller
    width: Math.max(0, Math.min(420, parent ? parent.width - 48 : 420))
    Layout.fillWidth: false
    Layout.preferredWidth: Math.max(0, Math.min(420, parent ? parent.width - 48 : 420))

    Rectangle {
        Layout.alignment: Qt.AlignHCenter
        Layout.preferredWidth: 72
        Layout.preferredHeight: 72
        radius: Theme.material ? Theme.rounding.large : 36
        color: empty.error ? Theme.errorContainer : Theme.surfaceContainerHigh
        Icon {
            anchors.centerIn: parent
            name: empty.error ? "error" : empty.icon
            size: 32
            color: empty.error ? Theme.m3onErrorContainer : Theme.m3onSurfaceVariant
        }
    }
    AppText {
        Layout.fillWidth: true
        Layout.topMargin: 6
        visible: text.length > 0
        text: empty.title
        color: Theme.m3onSurface
        font.pixelSize: Theme.font.large
        font.weight: Font.DemiBold
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
    }
    AppText {
        Layout.fillWidth: true
        visible: text.length > 0
        text: empty.detail
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.normal
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
        maximumLineCount: 4
        elide: Text.ElideRight
    }
    TextButton {
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: 6
        visible: empty.actionLabel.length > 0
        kind: "tonal"
        text: empty.actionLabel
        onClicked: empty.action()
    }
}
