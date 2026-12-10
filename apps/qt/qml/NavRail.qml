import QtQuick
import QtQuick.Layouts

/// The Material 3 Expressive navigation drawer, 236 wide as the GPUI skin draws it: the source at
/// the head, each section a full pill of icon and label, the selected one in the secondary
/// container, and settings at the foot.
Item {
    id: rail
    implicitWidth: 236

    readonly property var sections: {
        const list = [
            { id: "home", icon: "home", label: qsTr("Home") },
            { id: "search", icon: "search", label: qsTr("Search") },
            { id: "library", icon: "library", label: qsTr("Library") }
        ]
        if (Store.capabilities.discover)
            list.splice(1, 0, { id: "discover", icon: "sparkle", label: qsTr("Discover") })
        list.push({ id: "radio", icon: "radio", label: qsTr("Radio") })
        return list
    }

    readonly property var extras: [
        { id: "stats", icon: "stats", label: qsTr("Listening") },
        { id: "downloads", icon: "download", label: qsTr("Downloads") }
    ]
    readonly property var browse: (Store.capabilities.pages || [])
        .filter(page => !(page.label && page.label.value === "home"))
        .map(page => ({ id: "page:" + page.id, icon: Api.glyph(page.icon, "explore"), label: Api.text(page.label), page: page }))

    ColumnLayout {
        anchors.fill: parent
        anchors.leftMargin: 12
        anchors.rightMargin: 2
        anchors.topMargin: 34
        anchors.bottomMargin: 12
        spacing: 2

        SourceButton {
            Layout.fillWidth: true
            Layout.bottomMargin: 14
        }

        Repeater {
            model: rail.sections
            delegate: DrawerItem {
                required property var modelData
                Layout.fillWidth: true
                icon: modelData.icon
                label: modelData.label
                selected: Nav.section === modelData.id
                onClicked: Nav.go(modelData.id)
            }
        }

        Flickable {
            id: scroller
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.topMargin: 10
            property Wheel wheel: Wheel { flick: scroller }
            clip: true
            contentHeight: more.implicitHeight
            boundsBehavior: Flickable.StopAtBounds

            Column {
                id: more
                width: parent.width
                spacing: 2

                Repeater {
                    model: rail.extras.concat(rail.browse.length > 0 ? [{ heading: qsTr("Browse") }] : []).concat(rail.browse)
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
                        Text {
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
                        selected: Nav.section === modelData.id
                        onClicked: modelData.page ? Nav.goPage(modelData.page.id, modelData.label) : Nav.go(modelData.id)
                    }
                }

                Item {
                    width: more.width
                    height: 40
                    visible: Store.playlists.length > 0 || canCreate
                    readonly property bool canCreate: !!Store.capabilities.playlists && Store.capabilities.playlists !== "PLAYLIST_CAPABILITY_NONE"
                    Text {
                        anchors.left: parent.left
                        anchors.leftMargin: 16
                        anchors.bottom: parent.bottom
                        anchors.bottomMargin: 8
                        text: qsTr("Playlists")
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.smaller
                        font.weight: Font.DemiBold
                    }
                    IconButton {
                        anchors.right: parent.right
                        anchors.rightMargin: 4
                        anchors.bottom: parent.bottom
                        visible: parent.canCreate
                        size: 32
                        icon: "add"
                        tip: qsTr("New playlist")
                        onClicked: Nav.newPlaylist([])
                    }
                }

                Repeater {
                    model: Store.playlists
                    delegate: DrawerItem {
                        id: listed
                        required property var modelData
                        width: more.width
                        small: true
                        icon: "playlist"
                        label: modelData.name
                        onClicked: Nav.open("PlaylistPage", { playlistId: modelData.id, title: modelData.name })
                        onMenu: (x, y) => Nav.menu(Nav.playlistMenu(modelData), listed, x, y)
                    }
                }
            }
        }

        DrawerItem {
            Layout.fillWidth: true
            icon: "settings"
            label: qsTr("Settings")
            selected: Nav.section === "settings"
            onClicked: Nav.go("settings")
        }
    }

    component DrawerItem: Item {
        id: item
        property string icon
        property string label
        property bool selected: false
        property bool small: false
        signal clicked
        signal menu(real x, real y)

        implicitHeight: small ? 44 : 52

        Rectangle {
            anchors.fill: parent
            radius: height / 2
            color: item.selected ? Theme.secondaryContainer : "transparent"
            Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
            StateLayer {
                radius: parent.radius
                color: item.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                onClicked: mouse => mouse.button === Qt.RightButton ? item.menu(mouse.x, mouse.y) : item.clicked()
            }
        }

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 16
            anchors.rightMargin: 16
            spacing: 12
            Icon {
                name: item.icon
                size: item.small ? 20 : 24
                color: item.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
            }
            Text {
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
