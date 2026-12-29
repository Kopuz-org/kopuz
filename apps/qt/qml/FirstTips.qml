pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

Rectangle {
    id: tips
    LayoutMirroring.enabled: Api.rtl
    LayoutMirroring.childrenInherit: true
    readonly property string shortcut: Commands.keyLabel(Commands.get("app.palette")?.keys[0] || "")
    implicitWidth: Theme.minimumPageWidth * 0.65
    implicitHeight: body.implicitHeight + 2 * Theme.spacing.larger
    color: Theme.surfaceContainerHigh
    radius: Theme.rounding.large
    border.width: 1
    border.color: Theme.outlineVariant
    MouseArea { anchors.fill: parent }
    ColumnLayout {
        id: body
        width: parent.width - Theme.spacing.larger * 2
        anchors.centerIn: parent
        spacing: Theme.spacing.normal
        RowLayout {
            Layout.fillWidth: true
            AppText {
                Layout.fillWidth: true
                color: Theme.m3onSurface
                text: Api.t("tips_title")
                font.pixelSize: Theme.font.large
                font.weight: Theme.weighted(Font.DemiBold, Theme.font.large)
                wrapMode: Text.Wrap
            }
            IconButton {
                objectName: "closeTips"
                icon: "close"
                tip: Api.t("close")
                onClicked: UiPrefs.set("tipsClosed", true)
            }
        }
        Repeater {
            model: [
                { icon: "search", text: (tips.shortcut || Api.t("command_palette")) + " " + Api.t("tips_search") },
                { icon: "note", text: Api.t("tips_now_playing") },
                { icon: "library", text: Api.t("tips_source_switcher") }
            ]
            delegate: RowLayout {
                required property var modelData
                Layout.fillWidth: true
                spacing: Theme.spacing.normal
                Icon { name: modelData.icon; size: Theme.font.large; color: Theme.primaryIndicator }
                AppText {
                    Layout.fillWidth: true
                    color: Theme.m3onSurface
                    text: modelData.text
                    wrapMode: Text.Wrap
                }
            }
        }
    }
}
