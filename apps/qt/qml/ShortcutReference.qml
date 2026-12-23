pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

Dialog {
    id: sheet
    icon: "key"
    title: Api.t("keyboard_shortcuts")
    width: Math.min(840, (parent ? parent.width / Desktop.uiScale : 900) - 48)
    readonly property var groups: [Api.t("shortcuts_playback"), Api.t("shortcuts_queue"), Api.t("library"),
        Api.t("interface_nav"), Api.t("view"), Api.t("shortcuts_app")].map((title, index) => ({
            title, commands: Commands.list.filter(command => Commands.groupIndex(command) === index && command.keys.length)
        })).filter(group => group.commands.length)

    GridLayout {
        Layout.fillWidth: true
        columns: sheet.width >= 700 ? 2 : 1
        uniformCellWidths: true
        columnSpacing: Theme.spacing.large
        rowSpacing: Theme.spacing.large
        Repeater {
            model: sheet.groups
            delegate: ColumnLayout {
                id: section
                required property var modelData
                Layout.fillWidth: true
                Layout.alignment: Qt.AlignTop
                spacing: Theme.spacing.small
                AppText {
                    text: section.modelData.title
                    color: Theme.primaryText
                    font.weight: Font.DemiBold
                }
                Repeater {
                    model: section.modelData.commands
                    delegate: RowLayout {
                        id: entry
                        required property var modelData
                        Layout.fillWidth: true
                        AppText {
                            Layout.fillWidth: true
                            text: entry.modelData.label
                            color: Theme.m3onSurface
                            wrapMode: Text.Wrap
                        }
                        Rectangle {
                            implicitHeight: key.implicitHeight + Theme.spacing.small
                            implicitWidth: key.implicitWidth + Theme.spacing.normal
                            radius: Theme.rounding.small
                            color: Theme.surfaceContainerHighest
                            AppText {
                                id: key
                                anchors.centerIn: parent
                                text: Commands.keyLabel(entry.modelData.keys[0])
                                color: Theme.m3onSurfaceVariant
                                font.pixelSize: Theme.font.small
                            }
                        }
                    }
                }
            }
        }
    }
    actions: TextButton { text: Api.t("close"); onClicked: sheet.close() }
}
