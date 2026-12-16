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
            tip: UiPrefs.values.railExpanded ? qsTr("Collapse navigation") : qsTr("Expand navigation")
            onClicked: UiPrefs.set("railExpanded", !UiPrefs.values.railExpanded)
        }
        IconButton {
            icon: "back"
            disabled: !Nav.canGoBack
            tip: Api.t("go_back")
            onClicked: Nav.back()
        }
        IconButton {
            icon: "chevron_right"
            disabled: !Nav.canGoForward
            tip: Api.t("go_forward")
            onClicked: Nav.forward()
        }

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
            tip: Api.t("settings")
            onClicked: Nav.go("settings")
        }
    }
}
