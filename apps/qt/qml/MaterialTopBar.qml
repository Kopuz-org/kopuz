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

        // Three buttons on each side keep the search field centered.
        IconButton {
            icon: "lyrics"
            toggle: true
            checked: Nav.paneOpen("lyrics")
            disabled: !Store.track && !Nav.paneOpen("lyrics")
            tip: qsTr("Show Lyrics")
            onClicked: Nav.togglePane("lyrics")
        }
        IconButton {
            icon: "queue"
            toggle: true
            checked: !!Nav.pane
            tip: Api.t(checked ? "hide_side_panel" : "up_next")
            onClicked: Nav.pane = checked ? "" : "queue"
        }
        IconButton {
            id: bell
            icon: "notifications"
            size: 40
            tip: Store.unreadNotices > 0 ? qsTr("Notifications (%1 new)").arg(Store.unreadNotices) : Api.t("notifications")
            onClicked: Nav.menu(Nav.noticesMenu(), bell, 0, bell.height + 4)
            Rectangle {
                visible: Store.unreadNotices > 0
                anchors.top: parent.top
                anchors.right: parent.right
                width: 8
                height: 8
                radius: 4
                color: Theme.error
            }
        }
    }
}
