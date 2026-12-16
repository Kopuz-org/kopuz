pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

RowLayout {
    id: group
    required property int side
    required property var host
    readonly property var buttons: Desktop.windowButtons(Desktop.plasma ? ":minimize,maximize,close" : Desktop.buttonLayout, side)
    visible: host.customTitle && (Desktop.gnome || Desktop.plasma) && buttons.length > 0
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
            text: modelData === "close" ? Api.t("close") : modelData === "minimize" ? Api.t("minimize")
                : restore ? Api.t("restore_window") : Api.t("maximize")
            readonly property string actionName: restore ? "restore" : modelData
            readonly property string symbol: "window-" + actionName + (Desktop.plasma ? "" : "-symbolic")
            readonly property bool themed: !!Desktop.hints.windowIcons?.includes(symbol)
            readonly property bool closeHover: modelData === "close" && (hovered || down)
            icon.name: themed ? symbol : ""
            icon.source: themed ? "" : "../assets/adwaita/window-" + actionName + "-symbolic.png"
            icon.width: 16
            icon.height: 16
            icon.color: closeHover ? Theme.m3onError : Theme.m3onSurface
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
                    color: control.closeHover ? Theme.errorFill
                        : Theme.alpha(Theme.m3onSurface, control.down ? 0.21 : control.hovered ? 0.15 : Desktop.plasma ? 0 : 0.09)
                    border.width: Desktop.keyboardNavigation && control.visualFocus ? 2 : 0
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
