import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

Rectangle {
    color: Theme.chrome
    id: rail
    LayoutMirroring.enabled: Api.rtl
    LayoutMirroring.childrenInherit: true
    readonly property bool iconsOnly: height < 142 + 58 * (Nav.visibleDestinations.length + 1)
    readonly property bool expanded: UiPrefs.values.railExpanded
    FontMetrics {
        id: metrics
        font.family: Theme.interfaceFont
        font.pixelSize: Theme.font.smaller
        font.weight: Font.Bold
    }
    readonly property int compactWidth: {
        const inset = Math.max(12, metrics.font.pixelSize)
        return Math.min(UiPrefs.defaults.panelWidth, Math.max(94,
            ...strip.model.map(item => Math.ceil(metrics.advanceWidth(item.label)) + 2 * inset),
            Nav.hasBar ? 0 : Math.ceil(metrics.advanceWidth(Api.t("settings"))) + 2 * inset))
    }
    implicitWidth: expanded ? Math.max(UiPrefs.defaults.panelWidth, UiPrefs.values.panelWidth) : iconsOnly ? 94 : compactWidth
    implicitHeight: railLayout.implicitHeight + Theme.spacing.normal * 2
    Behavior on implicitWidth { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.OutCubic } }
    readonly property bool panel: expanded && UiPrefs.values.panel

    readonly property var browse: (Store.capabilities.pages || [])
        .filter(page => !(page.label && page.label.value === "home"))
        .map(page => ({ id: "page:" + page.id, icon: Api.glyph(page.icon, "explore"), label: Api.text(page.label), page: page }))

    readonly property bool headerToggle: Desktop.gnome && Nav.hasBar

    ColumnLayout {
        id: railLayout
        anchors.fill: parent
        anchors.leftMargin: rail.expanded ? 12 : 6
        anchors.rightMargin: rail.expanded ? 12 : 6
        anchors.topMargin: Nav.hasBar ? 10 : 12
        anchors.bottomMargin: 12
        spacing: 2

        component RailToggle: IconButton {
            objectName: visible ? "toggleRail" : ""
            Layout.alignment: rail.expanded ? Qt.AlignLeft : Qt.AlignHCenter
            Layout.leftMargin: rail.expanded ? 8 : 0
            icon: Nav.hasBar ? (rail.expanded ? "back" : "chevron_right") : "menu"
            tip: rail.expanded ? Api.t("qt_collapse") : Api.t("qt_expand")
            size: 44
            onClicked: UiPrefs.set("railExpanded", !rail.expanded)
        }

        RailToggle { visible: !rail.headerToggle }
        SearchTrigger {
            visible: !Nav.hasBar
            Layout.fillWidth: rail.expanded
            Layout.preferredWidth: rail.expanded ? implicitWidth : implicitHeight
            Layout.alignment: Qt.AlignHCenter
        }
        Flickable {
            id: scroller
            Controls.ScrollBar.vertical: ThemedScrollBar {
                id: indicator
                surface: rail.color
            }
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.topMargin: 0
            property Wheel wheel: Wheel { flick: scroller }
            clip: true
            implicitHeight: more.implicitHeight
            contentHeight: more.implicitHeight
            bottomMargin: contentHeight > height ? Theme.spacing.normal : 0
            boundsBehavior: Flickable.StopAtBounds

            Column {
                id: more
                width: scroller.width - (indicator.visible ? Theme.spacing.normal : 0)
                spacing: 2

                RovingStrip {
                    id: strip
                    objectName: "railDestinations"
                    width: more.width
                    vertical: true
                    viewport: scroller
                    model: Nav.visibleDestinations.filter(item => item.id !== "search")
                    delegate: DrawerItem {
                        required property var modelData
                        objectName: "nav." + modelData.id
                        width: strip.width
                        icon: modelData.icon
                        label: modelData.label
                        hint: Commands.tip("nav." + modelData.id, label)
                        selected: Nav.selected(modelData.id)
                        roving: true
                        onClicked: Nav.destination(modelData.id)
                    }
                }
                Repeater {
                    model: !rail.expanded ? [] : (rail.browse.length > 0 ? [{ heading: Api.t("browse") }] : []).concat(rail.browse)
                    delegate: Loader {
                        required property var modelData
                        width: more.width
                        sourceComponent: modelData.heading ? heading : drawerEntry
                        property var entryData: modelData
                    }
                }

                HistoryControls {
                    visible: !Nav.hasBar
                    vertical: !rail.expanded
                    anchors.horizontalCenter: parent.horizontalCenter
                }
                StatusCluster {
                    visible: !Nav.hasBar
                    vertical: !rail.expanded
                    anchors.horizontalCenter: parent.horizontalCenter
                }
                OfflineChip {
                    visible: Store.offline && !Nav.hasBar
                    compact: !rail.expanded
                    anchors.horizontalCenter: parent.horizontalCenter
                }
                SourceButton {
                    objectName: "railSource"
                    visible: !Nav.hasBar && Store.config.showSourceToggle !== false
                    railOnly: !rail.expanded
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: rail.expanded ? more.width : implicitWidth
                }
                Component {
                    id: heading
                    Item {
                        height: 34
                        AppText {
                            anchors.left: parent.left
                            anchors.leftMargin: Theme.navInset
                            anchors.bottom: parent.bottom
                            anchors.bottomMargin: 6
                            text: parent.parent.entryData.heading
                            color: Theme.m3onSurfaceVariant
                            font.pixelSize: Theme.font.smaller
                            font.weight: Font.DemiBold
                        }
                    }
                }

                Component {
                    id: drawerEntry
                    DrawerItem {
                        readonly property var modelData: parent.entryData
                        small: true
                        icon: modelData.icon
                        label: modelData.label
                        selected: Nav.section === modelData.id
                        onClicked: modelData.page ? Nav.goPage(modelData.page.id, modelData.label) : Nav.go(modelData.id)
                    }
                }

            }
        }

        RailToggle { visible: rail.headerToggle }
        PanelToggle {
            visible: !Nav.hasBar && available
            Layout.alignment: rail.expanded ? Qt.AlignLeft : Qt.AlignHCenter
            Layout.leftMargin: rail.expanded ? Theme.unit : 0
        }

        DrawerItem {
            visible: !Nav.hasBar
            Layout.fillWidth: true
            icon: "settings"
            label: Api.t("settings")
            hint: Commands.tip("app.settings", label)
            selected: Nav.section === "settings"
            onClicked: Nav.go("settings")
        }
    }

    component DrawerItem: Item {
        id: item
        property alias focusTarget: target
        property bool roving: false
        property string hint: label
        property var artwork: null
        property string icon
        property string label
        property bool selected: false
        property bool small: false
        signal clicked
        signal menu(real x, real y)
        onMenu: (x,y) => Nav.menu(Nav.customizeMenu(), item, x, y)

        readonly property bool stacked: !rail.expanded && !small
        implicitHeight: !stacked ? (small ? 44 : Theme.navRowHeight) : rail.iconsOnly ? 44
            : Math.max(44, Math.min(76, (rail.height - 142) / (Nav.visibleDestinations.length + 1)))

        Column {
            anchors.centerIn: parent
            visible: item.stacked
            spacing: 4
            Rectangle {
                width: 56
                height: 32
                anchors.horizontalCenter: parent.horizontalCenter
                radius: 16
                color: item.selected ? Theme.secondaryContainer : "transparent"
                Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
                Icon {
                    anchors.centerIn: parent
                    name: item.icon
                    size: 22
                    color: item.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                }
            }
            AppText {
                id: caption
                objectName: "railLabel"
                visible: !rail.iconsOnly
                width: item.width - 2
                text: item.label
                color: item.selected ? Theme.m3onSurface : Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.smaller
                font.weight: item.selected ? Font.Bold : Font.Medium
                horizontalAlignment: Text.AlignHCenter
                elide: Text.ElideRight
            }
        }

        Rectangle {
            anchors.fill: parent
            radius: height / 2
            color: !item.stacked && item.selected ? Theme.secondaryContainer : "transparent"
            Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
            StateLayer {
                id: target
                focusable: !item.roving
                role: focusable ? Accessible.Button : Accessible.PageTab
                radius: parent.radius
                color: item.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                label: item.label
                Tooltip { text: item.hint; shown: item.stacked && (rail.iconsOnly || caption.truncated) && (target.containsMouse || target.activeFocus) }
                onClicked: mouse => {
                    if (mouse.button === Qt.RightButton)
                        item.menu(mouse.x, mouse.y)
                }
                onActivated: item.clicked()
                onMenuRequested: (x, y) => item.menu(x, y)
            }
        }

        RowLayout {
            visible: !item.stacked
            anchors.fill: parent
            anchors.leftMargin: Theme.navInset
            anchors.rightMargin: Theme.navInset
            spacing: 12
            Cover {
                visible: !!item.artwork
                artwork: item.artwork
                Layout.preferredWidth: 28
                Layout.preferredHeight: 28
                radius: 5
            }
            Icon {
                visible: !item.artwork
                name: item.icon
                size: item.small ? 20 : Theme.navIcon
                color: item.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
            }
            AppText {
                Layout.fillWidth: true
                text: item.label
                color: item.selected ? Theme.m3onSecondaryContainer : item.small ? Theme.m3onSurfaceVariant : Theme.m3onSurface
                font.pixelSize: item.small ? Theme.font.normal : 14
                font.weight: item.selected ? Font.Bold : Font.Medium
                elide: Text.ElideRight
            }
        }
    }
}
