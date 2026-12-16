import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Rectangle {
    property ScrollEdges contentEdges: null
    color: contentEdges ? contentEdges.headerTone : Theme.surface
    Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
    id: bar
    property bool dragWindow: false
    implicitHeight: 64

    WindowDrag { visible: bar.dragWindow }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 20
        anchors.rightMargin: 20
        spacing: 4

        IconButton {
            objectName: "toggleRail"
            icon: "menu"
            toggle: true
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

        PanelToggle {}
        StatusCluster {}
        OfflineChip { compact: bar.width < 1060 }
        SourceButton {
            visible: Store.config.showSourceToggle !== false
            compact: !railOnly
            railOnly: bar.width < 900
        }
        IconButton {
            icon: "settings"
            tip: Commands.tip("app.settings", Api.t("settings"))
            onClicked: Nav.go("settings")
        }
    }
}
