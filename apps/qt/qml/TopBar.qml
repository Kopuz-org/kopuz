import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Rectangle {
    id: bar
    property bool dragWindow: false
    readonly property bool integrated: Desktop.gnome && Desktop.titlebar === "custom"
    implicitHeight: integrated ? Math.max(47, Theme.font.larger + 24) : Theme.toolbarButton + Theme.spacing.larger
    color: Theme.surface

    WindowDrag { visible: bar.dragWindow }

    readonly property bool sidebar: Nav.effectivePosition === "left"
    readonly property bool labels: width >= slots.advanceWidth + sections.length * Theme.toolbarButton * 1.8 + Theme.toolbarButton * 19
    TextMetrics {
        id: slots
        font.pixelSize: Theme.font.normal
        text: bar.sections.map(item => item.label).join(" ")
    }
    readonly property var sections: Nav.visibleDestinations.filter(item => ["search", "stats", "downloads"].indexOf(item.id) < 0)
    readonly property var browse: (Store.capabilities.pages || [])
        .filter(page => !(page.label && page.label.value === "home"))

    Rectangle {
        visible: !Theme.material && !(Desktop.gnome && bar.dragWindow)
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
            toggle: true
            checked: !Nav.sidebarHidden
            tip: Api.t("toggle_sidebar")
            onClicked: Nav.sidebarHidden = !Nav.sidebarHidden
        }
        HistoryControls { refresh: bar.sidebar }
        RovingStrip {
            id: destinations
            objectName: "topDestinations"
            model: bar.sidebar ? [] : bar.sections
            delegate: Tab {
                required property var modelData
                objectName: "nav." + modelData.id
                icon: modelData.icon
                label: modelData.label
                hint: Commands.tip("nav." + modelData.id, label)
                selected: Nav.selected(modelData.id)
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
            topStrip: !bar.sidebar
        }

        Item { Layout.fillWidth: true; Layout.minimumWidth: 12 }

        IconButton {
            visible: !bar.integrated && !bar.sidebar && !UiPrefs.values.hiddenNav.includes("stats")
            icon: "stats"
            size: 32
            toggle: true
            checked: Nav.section === "stats"
            tip: Commands.tip("nav.stats", Api.t("mac_listening"))
            onClicked: Nav.go("stats")
        }
        PanelToggle {}
        DockToggle { visible: bar.sidebar }
        StatusCluster { compact: bar.integrated }
        OfflineChip { compact: bar.width < 1160 }
        SourceButton {
            visible: Store.config.showSourceToggle !== false
            compact: !railOnly
            railOnly: bar.width < 900 || (Store.offline && bar.width < 1100)
            Layout.leftMargin: 4
        }
        IconButton {
            visible: !bar.integrated
            icon: "settings"
            size: 32
            toggle: true
            checked: Nav.section === "settings"
            tip: Commands.tip("app.settings", Api.t("settings"))
            onClicked: Nav.go("settings")
        }
    }

    component Tab: Item {
        id: tab
        property string icon
        property alias focusTarget: tabArea
        property string hint: label
        property string label
        property bool selected: false
        property bool chevron: false
        signal clicked

        implicitWidth: row.implicitWidth + 20
        implicitHeight: 32

        Rectangle {
            anchors.fill: parent
            radius: Theme.material ? height / 2 : Theme.rounding.small
            color: tab.selected ? (Theme.material || Theme.system ? Theme.secondaryContainer : Theme.surfaceContainerHigh) : "transparent"
            StateLayer {
                id: tabArea
                radius: parent.radius
                label: tab.label
                focusable: tab.chevron
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                onClicked: mouse => { if (mouse.button === Qt.RightButton) Nav.menu(Nav.customizeMenu(), tab, mouse.x, mouse.y) }
                onMenuRequested: (x,y) => Nav.menu(Nav.customizeMenu(), tab, x, y)
                Tooltip { text: tab.hint; shown: !bar.labels && (tabArea.containsMouse || tabArea.activeFocus) }
                onActivated: tab.clicked()
            }
        }
        Rectangle {
            visible: !Theme.material && tab.selected
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: parent.bottom
            anchors.bottomMargin: 1
            width: parent.width - 20
            height: 2
            radius: 1
            color: Theme.system ? Theme.primaryIndicator : Theme.m3onSurface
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
                visible: bar.labels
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
