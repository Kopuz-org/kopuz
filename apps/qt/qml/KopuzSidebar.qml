import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

Rectangle {
    id: sidebar
    property bool onRight: false
    LayoutMirroring.enabled: Api.rtl
    LayoutMirroring.childrenInherit: true
    implicitWidth: Math.max(196, Math.min(260, UiPrefs.defaults.panelWidth))
    implicitHeight: scroller.contentHeight + (panelButton.visible ? panelButton.height + 2 * Theme.unit : 0)
    color: Theme.surface

    readonly property var entries: {
        if (!Theme.sectioned) return Nav.visibleDestinations.filter(item => item.id !== "search")
        const byId = {}
        for (const item of Nav.destinations) byId[item.id] = item
        return [
            Object.assign({},byId.home,{heading:Api.t("discover")}), Store.canDiscover && byId.discover, byId.radio,
            { id:"library", icon:"library", label:Api.t("tracks"), heading:Api.t("library") },
            { id:"albums", icon:"album", label:Api.t("albums") },
            { id:"artists", icon:"person", label:Api.t("artists") },
            byId.favorites, Object.assign({},byId.stats,{label:Api.t("activity")}), byId.playlists,
            Object.assign({},byId.downloads,{heading:Api.t("settings_tools")}),
            { id:"settings", icon:"settings", label:Api.t("settings") }
        ].filter(Boolean)
    }
    readonly property var browse: (Store.capabilities.pages || [])
        .filter(page => !(page.label && page.label.value === "home"))

    Rectangle {
        x: sidebar.onRight ? 0 : sidebar.width - 1
        width: 1
        height: parent.height
        color: Theme.outlineVariant
    }

    PanelToggle {
        id: panelButton
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: Theme.unit
    }

    Flickable {
        id: scroller
        anchors.fill: parent
        anchors.bottomMargin: panelButton.visible ? panelButton.height + 2 * Theme.unit : 0
        anchors.leftMargin: sidebar.onRight ? 1 : 0
        anchors.rightMargin: sidebar.onRight ? 0 : 1
        contentHeight: column.implicitHeight + column.y * 2
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        property Wheel wheel: Wheel { flick: scroller }
        Controls.ScrollBar.vertical: ThemedScrollBar { surface: sidebar.color }

        ColumnLayout {
            id: column
            x: 8
            y: 10
            width: scroller.width - 16
            spacing: 2

            HistoryControls {
                visible: !Nav.hasBar
                Layout.alignment: Qt.AlignHCenter
            }
            SearchTrigger {
                visible: !Nav.hasBar
                Layout.fillWidth: true
                Layout.bottomMargin: Theme.spacing.small
            }
            RovingStrip {
                id: strip
                objectName: "sidebarDestinations"
                Layout.fillWidth: true
                model: sidebar.entries
                vertical: true
                viewport: scroller
                delegate: ColumnLayout {
                    id: entry
                    required property var modelData
                    readonly property alias focusTarget: place.focusTarget
                    width: strip.width
                    spacing: 0
                    Heading {
                        visible: !!entry.modelData.heading
                        text: entry.modelData.heading || ""
                    }
                    Place {
                        id: place
                        objectName: "nav." + entry.modelData.id
                        roving: true
                        icon: entry.modelData.icon
                        label: entry.modelData.label
                        selected: Nav.selected(entry.modelData.id)
                        onClicked: Nav.destination(entry.modelData.id)
                    }
                }
            }

            Heading {
                visible: sidebar.browse.length > 0
                text: Api.t("browse")
            }
            Repeater {
                model: sidebar.browse
                delegate: Place {
                    required property var modelData
                    icon: Api.glyph(modelData.icon, "explore")
                    label: Api.text(modelData.label)
                    selected: Nav.section === "page:" + modelData.id
                    onClicked: Nav.goPage(modelData.id, Api.text(modelData.label))
                }
            }
            StatusCluster {
                visible: !Nav.hasBar
                Layout.alignment: Qt.AlignHCenter
            }
            OfflineChip { visible: !Nav.hasBar && Store.offline; compact: sidebar.width < 180; Layout.alignment: Qt.AlignHCenter }
            SourceButton {
                visible: !Nav.hasBar && Store.config.showSourceToggle !== false
                Layout.fillWidth: true
            }
            Place {
                visible: !Nav.hasBar && !Theme.sectioned
                label: Api.t("settings")
                selected: Nav.section === "settings"
                icon: "settings"
                onClicked: Nav.go("settings")
            }
        }
    }

    component Heading: AppText {
        Layout.leftMargin: 6
        Layout.topMargin: 10
        Layout.bottomMargin: 2
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.smaller
        font.weight: Font.DemiBold
    }

    component Place: Item {
        id: row
        property alias focusTarget: target
        property bool roving: false
        property string icon
        property string label
        property bool selected: false
        signal clicked
        signal menu(real x, real y)
        onMenu: (x,y) => Nav.menu(Nav.customizeMenu(), row, x, y)

        Layout.fillWidth: true
        implicitHeight: Theme.navRowHeight

        Rectangle {
            anchors.fill: parent
            radius: Theme.rounding.normal
            color: row.selected ? (Theme.system ? Theme.secondaryContainer : Theme.surfaceContainerHigh) : "transparent"
            StateLayer {
                id: target
                focusable: !row.roving
                role: focusable ? Accessible.Button : Accessible.PageTab
                radius: parent.radius
                color: row.selected && Theme.system ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                label: row.label
                onClicked: mouse => {
                    if (mouse.button === Qt.RightButton)
                        row.menu(mouse.x, mouse.y)
                }
                onActivated: row.clicked()
                onMenuRequested: (x, y) => row.menu(x, y)
            }
        }
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: Theme.navInset
            anchors.rightMargin: 8
            spacing: 10
            Icon {
                visible: row.icon.length > 0
                name: row.icon
                size: Theme.navIcon
                color: row.selected ? (Theme.system ? Theme.m3onSecondaryContainer : Theme.m3onSurface) : Theme.m3onSurfaceVariant
            }
            AppText {
                Layout.fillWidth: true
                text: row.label
                color: row.selected ? (Theme.system ? Theme.m3onSecondaryContainer : Theme.m3onSurface) : Theme.alpha(Theme.m3onSurface, 0.85)
                font.pixelSize: Theme.font.normal
                font.weight: row.selected ? Font.DemiBold : Font.Medium
                elide: Text.ElideRight
            }
        }
    }
}
