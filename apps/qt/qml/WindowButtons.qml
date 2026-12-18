pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

RowLayout {
    id: group
    required property int side
    required property var host
    readonly property var buttons: Desktop.windowButtons(Desktop.buttonLayout, side)
    LayoutMirroring.enabled: Desktop.gnome && Api.rtl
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
            readonly property bool menuButton: modelData === "menu"
            readonly property bool spacer: modelData === "spacer"
            enabled: !spacer
            // A focused titlebar button owns Space before the global playback shortcut.
            Keys.onShortcutOverride: event => event.accepted = event.key === Qt.Key_Space && !event.modifiers
            Accessible.ignored: spacer
            implicitWidth: spacer ? 12 : 32
            implicitHeight: 32
            display: AbstractButton.IconOnly
            text: spacer ? "" : menuButton ? Api.t("menu_window")
                : modelData === "close" ? Api.t("close") : modelData === "minimize" ? Api.t("minimize")
                : restore ? Api.t("restore_window") : Api.t("maximize")
            readonly property string actionName: restore ? "restore" : modelData
            readonly property string symbol: "window-" + actionName + (Desktop.plasma ? "" : "-symbolic")
            readonly property bool closeHover: modelData === "close" && (hovered || down)
            icon.source: spacer ? "" : menuButton ? "../assets/logo.png"
                : Desktop.hints.windowIcons?.[symbol] || "../assets/" + (Desktop.plasma ? "breeze/" : "adwaita/") + symbol + ".png"
            icon.width: 16
            icon.height: 16
            icon.color: menuButton ? "transparent" : closeHover ? Theme.m3onError : Theme.m3onSurface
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
                if (menuButton)
                    group.host.windowMenu(control, 0, height)
                else if (modelData === "close")
                    group.host.close()
                else if (modelData === "minimize")
                    group.host.showMinimized()
                else
                    group.host.toggleMaximized()
            }
        }
    }
}
