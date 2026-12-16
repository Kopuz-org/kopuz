import QtQuick
import QtQuick.Layouts

Item {
    id: rail
    readonly property bool iconsOnly: height < 142 + 58 * (Nav.visibleDestinations.length + 1)
    readonly property bool expanded: UiPrefs.values.railExpanded
    implicitWidth: expanded ? UiPrefs.values.panelWidth : 94
    Behavior on implicitWidth { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.OutCubic } }
    readonly property bool panel: expanded && UiPrefs.values.panel

    readonly property var browse: (Store.capabilities.pages || [])
        .filter(page => !(page.label && page.label.value === "home"))
        .map(page => ({ id: "page:" + page.id, icon: Api.glyph(page.icon, "explore"), label: Api.text(page.label), page: page }))

    ColumnLayout {
        anchors.fill: parent
        anchors.leftMargin: rail.expanded ? 12 : 6
        anchors.rightMargin: 2
        anchors.topMargin: Store.materialTopBar ? 10 : 12
        anchors.bottomMargin: 12
        spacing: 2

        IconButton {
            objectName: "toggleRail"
            visible: !Store.materialTopBar
            Layout.alignment: rail.expanded ? Qt.AlignLeft : Qt.AlignHCenter
            Layout.leftMargin: rail.expanded ? 8 : 0
            icon: "menu"
            tip: rail.expanded ? qsTr("Collapse navigation") : qsTr("Expand navigation")
            size: 44
            onClicked: UiPrefs.set("railExpanded", !rail.expanded)
        }

        SearchTrigger {
            visible: !Store.materialTopBar
            Layout.fillWidth: rail.expanded
            Layout.preferredWidth: rail.expanded ? implicitWidth : implicitHeight
            Layout.alignment: Qt.AlignHCenter
        }
        SourceButton {
            objectName: "railSource"
            visible: Store.config.showSourceToggle !== false
            railOnly: !rail.expanded
            Layout.alignment: Qt.AlignHCenter
            Layout.fillWidth: rail.expanded
            Layout.bottomMargin: 10
        }

        Flickable {
            id: scroller
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.topMargin: 0
            property Wheel wheel: Wheel { flick: scroller }
            clip: true
            contentHeight: more.implicitHeight
            boundsBehavior: Flickable.StopAtBounds

            Column {
                id: more
                width: parent.width
                spacing: 2

                Repeater {
                    model: Nav.visibleDestinations.filter(item => item.id !== "search")
                    delegate: DrawerItem {
                        required property var modelData
                        width: more.width
                        icon: modelData.icon
                        label: modelData.label
                        selected: modelData.id === "playlists" ? (Nav.section === "library" && Nav.libraryTab === "playlists")
                            : modelData.id === "favorites" ? (Nav.section === "library" && Nav.libraryTab === "favorites")
                            : modelData.id === "library" ? (Nav.section === "library" && Nav.libraryTab !== "playlists" && Nav.libraryTab !== "favorites")
                            : Nav.section === modelData.id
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

                Component {
                    id: heading
                    Item {
                        height: 34
                        AppText {
                            anchors.left: parent.left
                            anchors.leftMargin: 16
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
                        selected: modelData.id === "playlists" ? (Nav.section === "library" && Nav.libraryTab === "playlists")
                            : modelData.id === "favorites" ? (Nav.section === "library" && Nav.libraryTab === "favorites")
                            : modelData.id === "library" ? (Nav.section === "library" && Nav.libraryTab !== "playlists" && Nav.libraryTab !== "favorites")
                            : Nav.section === modelData.id
                        onClicked: modelData.page ? Nav.goPage(modelData.page.id, modelData.label) : Nav.go(modelData.id)
                    }
                }

                Item {
                    width: more.width
                    height: 40
                    visible: rail.panel && UiPrefs.values.playlists && (Store.playlists.length > 0 || canCreate)
                    readonly property bool canCreate: !!Store.capabilities.playlists && Store.capabilities.playlists !== "PLAYLIST_CAPABILITY_NONE"
                    AppText {
                        anchors.left: parent.left
                        anchors.leftMargin: 16
                        anchors.bottom: parent.bottom
                        anchors.bottomMargin: 8
                        text: Api.t("playlists")
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.smaller
                        font.weight: Font.DemiBold
                    }
                    IconButton {
                        id: create
                        anchors.right: parent.right
                        anchors.rightMargin: 4
                        anchors.bottom: parent.bottom
                        visible: parent.canCreate
                        size: 32
                        icon: "add"
                        tip: qsTr("New playlist or folder")
                        onClicked: Nav.menu(Nav.createMenu(), create, 0, create.height)
                    }
                }

                Repeater {
                    model: !rail.panel ? [] : Store.sidebarRows.filter(row => row.kind === "pin" ? UiPrefs.values.pins : UiPrefs.values.playlists)
                    delegate: DrawerItem {
                        id: listed
                        required property var modelData
                        width: more.width - x
                        x: modelData.nested ? 16 : 0
                        small: true
                        icon: Store.rowIcon(modelData)
                        artwork: UiPrefs.values.playlistCovers && modelData.playlist ? modelData.playlist.artwork || null : null
                        label: Store.rowLabel(modelData)
                        selected: modelData.kind === "folder" && modelData.open
                        onClicked: Store.rowOpen(modelData)
                        onMenu: (x, y) => Nav.menu(Store.rowMenu(modelData), listed, x, y)
                        PlaylistDrop { playlist: listed.modelData.playlist || null }
                    }
                }
            }
        }

        DrawerItem {
            Layout.fillWidth: true
            icon: "settings"
            label: Api.t("settings")
            selected: Nav.section === "settings"
            onClicked: Nav.go("settings")
        }
    }

    component DrawerItem: Item {
        id: item
        property var artwork: null
        property string icon
        property string label
        property bool selected: false
        property bool small: false
        signal clicked
        signal menu(real x, real y)

        readonly property bool stacked: !rail.expanded && !small
        implicitHeight: !stacked ? (small ? 44 : 52) : rail.iconsOnly ? 44
            : Math.min(76, (rail.height - 142) / (Nav.visibleDestinations.length + 1))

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
                radius: parent.radius
                color: item.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                label: item.label
                Tooltip { text: item.label; shown: item.stacked && rail.iconsOnly && parent.containsMouse }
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
            anchors.leftMargin: 16
            anchors.rightMargin: 16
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
                size: item.small ? 20 : 24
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
