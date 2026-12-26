import QtQuick
import QtQuick.Layouts

Rectangle {
    id: callout
    required property string message
    readonly property string command: "flatpak override --user --talk-name=org.freedesktop.Flatpak moe.kopuz.kopuz"
    Layout.fillWidth: true
    implicitHeight: body.implicitHeight + 2 * Theme.spacing.larger
    radius: Theme.rounding.normal
    color: Theme.surfaceContainerHighest
    ColumnLayout {
        id: body
        width: parent.width - 2 * Theme.spacing.larger
        anchors.centerIn: parent
        spacing: Theme.spacing.normal
        AppText {
            Layout.fillWidth: true
            text: callout.message
            color: Theme.m3onSurface
            wrapMode: Text.Wrap
            Accessible.role: Accessible.AlertMessage
        }
        RowLayout {
            Layout.fillWidth: true
            AppText {
                Layout.fillWidth: true
                color: Theme.m3onSurfaceVariant
                text: callout.command
                wrapMode: Text.Wrap
            }
            TextButton {
                objectName: "copyHostCommand"
                kind: "tonal"
                text: Api.t("copy")
                onClicked: Nav.copy(callout.command, Api.t("qt_copied"))
            }
        }
    }
}
