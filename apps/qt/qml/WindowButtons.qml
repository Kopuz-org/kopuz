pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import QtCore

RowLayout {
    id: group
    required property int side
    required property var host
    readonly property var buttons: Desktop.windowButtons(Desktop.buttonLayout, side)
    visible: host.customTitle && Desktop.gnome && buttons.length > 0
    Layout.leftMargin: side === 0 ? 8 : 4
    Layout.rightMargin: side === 1 ? 8 : 4
    spacing: 4

    Repeater {
        model: group.buttons
        delegate: ToolButton {
            id: control
            required property string modelData
            readonly property bool restore: modelData === "maximize" && group.host.visibility === Window.Maximized
            objectName: "window." + modelData
            Layout.preferredWidth: 32
            Layout.preferredHeight: 32
            display: AbstractButton.IconOnly
            text: modelData === "close" ? qsTr("Close") : modelData === "minimize" ? qsTr("Minimize")
                : restore ? qsTr("Restore") : qsTr("Maximize")
            // The gtk3 platform theme can return an empty icon for a symbolic name.
            readonly property string symbol: "window-" + (restore ? "restore" : modelData) + "-symbolic"
            icon.source: Desktop.hints.svgIcons ? StandardPaths.locate(StandardPaths.GenericDataLocation,
                "icons/Adwaita/symbolic/ui/" + symbol + ".svg", StandardPaths.LocateFile) : ""
            icon.width: 16
            icon.height: 16
            icon.color: Theme.m3onSurface
            Icon {
                objectName: "windowFallback"
                anchors.centerIn: parent
                visible: !control.icon.source.toString()
                size: 16
                name: control.modelData === "close" ? "close" : control.modelData === "minimize" ? "remove"
                    : control.restore ? "unfold" : "open_full"
            }
            padding: 0
            ToolTip.text: text
            ToolTip.visible: hovered
            ToolTip.delay: Qt.styleHints.mousePressAndHoldInterval
            background: Item {
                Rectangle {
                    anchors.centerIn: parent
                    width: 24
                    height: width
                    radius: width / 2
                    color: Theme.alpha(Theme.m3onSurface, control.down ? 0.21 : control.hovered ? 0.15 : 0.09)
                    border.width: control.visualFocus ? 2 : 0
                    border.color: Theme.primaryIndicator
                }
            }
            onClicked: {
                if (modelData === "close")
                    group.host.close()
                else if (modelData === "minimize")
                    group.host.showMinimized()
                else
                    group.host.toggleMaximized()
            }
        }
    }
}
