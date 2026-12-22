import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Rectangle {
    id: bar
    color: Theme.surface
    property bool dragWindow: false
    property bool interactive: true
    readonly property bool integrated: Desktop.gnome && Desktop.titlebar === "custom"
    implicitHeight: integrated ? Math.max(47, Theme.font.larger + 24) : Desktop.mac ? Math.max(52, Theme.font.larger + 28) : 64

    WindowDrag { visible: bar.dragWindow }

    RowLayout {
        enabled: bar.interactive
        anchors.fill: parent
        anchors.leftMargin: Desktop.mac ? 12 : 20
        anchors.rightMargin: 20
        spacing: 4

        IconButton {
            objectName: "toggleRail"
            icon: "menu"
            toggle: !bar.integrated
            checked: !Nav.sidebarHidden
            tip: Api.t("toggle_sidebar")
            onClicked: Nav.sidebarHidden = !Nav.sidebarHidden
        }
        HistoryControls {}

        Item { Layout.fillWidth: true }

        SearchTrigger {
            Layout.fillWidth: true
            Layout.maximumWidth: implicitWidth
        }

        Item { Layout.fillWidth: true }

        DockToggle {}
        StatusCluster { compact: bar.integrated }
        OfflineChip { compact: bar.width < 1060 }
        SourceButton {
            visible: Store.config.showSourceToggle !== false
            compact: !railOnly
            railOnly: bar.width < 900
        }
        IconButton {
            visible: !bar.integrated
            icon: "settings"
            toggle: true
            checked: Nav.section === "settings"
            tip: Commands.tip("app.settings", Api.t("settings"))
            onClicked: Nav.go("settings")
        }
    }
}
