import QtQuick
import QtQuick.Layouts

/// One setting: its title and what it does on the left, its control on the right. A setting a
/// file or variable pins is dimmed and says which one.
Item {
    id: row
    property string title
    property string subtitle
    /// The setting's name in `Config`, for its lock; "" for a row that is not a stored setting.
    property string setting
    property bool disabled: false
    default property alias control: end.data

    readonly property string lock: setting ? Store.lockFor(setting) : ""
    readonly property bool inactive: disabled || lock.length > 0

    Layout.fillWidth: true
    implicitHeight: Math.max(56, text.implicitHeight + 24)

    ColumnLayout {
        id: text
        anchors.left: parent.left
        anchors.right: end.left
        anchors.leftMargin: 20
        anchors.rightMargin: 16
        anchors.verticalCenter: parent.verticalCenter
        spacing: 2
        opacity: row.inactive ? 0.5 : 1

        Text {
            Layout.fillWidth: true
            text: row.title
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.larger
            wrapMode: Text.Wrap
        }
        Text {
            Layout.fillWidth: true
            visible: row.subtitle.length > 0
            text: row.subtitle
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.normal
            wrapMode: Text.Wrap
        }
        RowLayout {
            visible: row.lock.length > 0
            spacing: 6
            Icon {
                name: "lock"
                size: 14
                color: Theme.m3onSurfaceVariant
            }
            Text {
                Layout.fillWidth: true
                text: row.lock
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.smaller
                wrapMode: Text.Wrap
            }
        }
    }

    RowLayout {
        id: end
        anchors.right: parent.right
        anchors.rightMargin: 16
        anchors.verticalCenter: parent.verticalCenter
        spacing: 8
        enabled: !row.inactive
        opacity: row.inactive ? 0.38 : 1
    }
}
