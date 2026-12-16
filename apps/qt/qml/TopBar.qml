import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Rectangle {
    id: bar
    property bool dragWindow: false
    implicitHeight: 48
    color: Theme.surface

    WindowDrag { visible: bar.dragWindow }

    readonly property bool sidebar: Nav.position === "left"
    readonly property var sections: Nav.visibleDestinations.filter(item => ["search", "stats", "downloads"].indexOf(item.id) < 0)
    readonly property var browse: (Store.capabilities.pages || [])
        .filter(page => !(page.label && page.label.value === "home"))

    Rectangle {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.rightMargin: bar.parent ? bar.width - bar.parent.width : 0
        anchors.bottom: parent.bottom
        height: 1
        color: Theme.outlineVariant
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 10
        anchors.rightMargin: 10
        spacing: 4

        IconButton {
            visible: bar.sidebar
            icon: "menu"
            size: 30
            tip: Nav.sidebarHidden ? qsTr("Show sidebar") : qsTr("Hide sidebar")
            onClicked: Nav.sidebarHidden = !Nav.sidebarHidden
        }
        IconButton {
            icon: "back"
            size: 30
            disabled: !Nav.canGoBack
            tip: Api.t("go_back")
            onClicked: Nav.back()
        }

        Item { Layout.preferredWidth: 6 }

        Repeater {
            model: bar.sidebar ? [] : bar.sections
            delegate: Tab {
                required property var modelData
                icon: modelData.icon
                label: modelData.label
                selected: modelData.id === "playlists" || modelData.id === "favorites"
                    ? (Nav.section === "library" && Nav.libraryTab === modelData.id)
                    : modelData.id === "library"
                    ? (Nav.section === "library" && Nav.libraryTab !== "playlists" && Nav.libraryTab !== "favorites")
                    : Nav.section === modelData.id
                onClicked: Nav.destination(modelData.id)
            }
        }
        Tab {
            id: browseTab
            visible: !bar.sidebar && bar.browse.length > 0
            icon: "explore"
            label: Api.t("browse")
            chevron: true
            selected: Nav.section.startsWith("page:")
            onClicked: Nav.menu(bar.browse.map(page => ({
                label: Api.text(page.label),
                icon: Api.glyph(page.icon, "explore"),
                checked: Nav.section === "page:" + page.id,
                action: () => Nav.goPage(page.id, Api.text(page.label))
            })), browseTab, 0, browseTab.height + 4)
        }

        Item { Layout.fillWidth: true; Layout.minimumWidth: 12 }

        SearchTrigger {
            Layout.fillWidth: true
            Layout.maximumWidth: implicitWidth
            visible: !bar.sidebar || Nav.sidebarHidden
        }

        Item { Layout.fillWidth: true; Layout.minimumWidth: 12 }

        IconButton {
            visible: !bar.sidebar && !UiPrefs.values.hiddenNav.includes("stats")
            icon: "stats"
            size: 32
            toggle: true
            checked: Nav.section === "stats"
            tip: qsTr("Listening")
            onClicked: Nav.go("stats")
        }
        IconButton {
            visible: !bar.sidebar && !UiPrefs.values.hiddenNav.includes("downloads")
            icon: "download"
            size: 32
            toggle: true
            checked: Nav.section === "downloads"
            tip: Api.t("downloads")
            onClicked: Nav.go("downloads")
        }
        IconButton {
            icon: "queue"
            size: Theme.spacing.extraLarge + Theme.spacing.smaller
            toggle: true
            checked: !!Nav.pane
            tip: Api.t(checked ? "hide_side_panel" : "up_next")
            onClicked: Nav.pane = checked ? "" : "queue"
        }
        IconButton {
            id: bell
            icon: "notifications"
            size: 32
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
        SourceButton {
            visible: Store.config.showSourceToggle !== false
            compact: !railOnly
            railOnly: bar.width < 840
            Layout.leftMargin: 4
        }
        IconButton {
            icon: "settings"
            size: 32
            toggle: true
            checked: Nav.section === "settings"
            tip: Api.t("settings")
            onClicked: Nav.go("settings")
        }
    }

    component Tab: Item {
        id: tab
        property string icon
        property string label
        property bool selected: false
        property bool chevron: false
        signal clicked

        implicitWidth: row.implicitWidth + 20
        implicitHeight: 32

        Rectangle {
            anchors.fill: parent
            radius: Theme.rounding.small
            color: tab.selected ? Theme.surfaceContainerHigh : "transparent"
            StateLayer {
                id: tabArea
                radius: parent.radius
                label: tab.label
                Tooltip { text: tab.label; shown: bar.width < 960 && (tabArea.containsMouse || tabArea.activeFocus) }
                onActivated: tab.clicked()
            }
        }
        Rectangle {
            visible: tab.selected
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: parent.bottom
            anchors.bottomMargin: 1
            width: parent.width - 20
            height: 2
            radius: 1
            color: Theme.m3onSurface
        }
        RowLayout {
            id: row
            anchors.centerIn: parent
            spacing: 6
            Icon {
                name: tab.icon
                size: 16
                color: tab.selected ? Theme.m3onSurface : Theme.m3onSurfaceVariant
            }
            AppText {
                visible: bar.width >= 960
                text: tab.label
                color: tab.selected ? Theme.m3onSurface : Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.normal
                font.weight: tab.selected ? Font.DemiBold : Font.Normal
            }
            Icon {
                visible: tab.chevron
                name: "expand_more"
                size: 14
                color: Theme.m3onSurfaceVariant
            }
        }
    }
}
