import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: state
    property string icon: "note"
    property string title
    property string detail
    property string actionLabel
    property bool error: false
    signal action()

    spacing: 10
    width: Math.min(420, parent ? parent.width - 48 : 420)

    Rectangle {
        Layout.alignment: Qt.AlignHCenter
        Layout.preferredWidth: 72
        Layout.preferredHeight: 72
        radius: Theme.material ? 24 : 36
        color: state.error ? Theme.errorContainer : Theme.surfaceContainerHigh
        Icon {
            anchors.centerIn: parent
            name: state.error ? "error" : state.icon
            size: 32
            color: state.error ? Theme.m3onErrorContainer : Theme.m3onSurfaceVariant
        }
    }
    AppText {
        Layout.fillWidth: true
        Layout.topMargin: 6
        visible: text.length > 0
        text: state.title
        color: Theme.m3onSurface
        font.pixelSize: Theme.font.large
        font.weight: Font.DemiBold
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
    }
    AppText {
        Layout.fillWidth: true
        visible: text.length > 0
        text: state.detail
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
        visible: state.actionLabel.length > 0
        kind: "tonal"
        text: state.actionLabel
        onClicked: state.action()
    }
}
