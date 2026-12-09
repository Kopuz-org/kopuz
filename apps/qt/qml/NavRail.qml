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

        Text {
            Layout.topMargin: 18
            Layout.leftMargin: 16
            Layout.bottomMargin: 6
            visible: Store.playlists.length > 0
            text: qsTr("Playlists")
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.smaller
            font.weight: Font.DemiBold
        }

        ListView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            model: Store.playlists
            boundsBehavior: Flickable.StopAtBounds
            delegate: DrawerItem {
                required property var modelData
                width: ListView.view.width
                height: 44
                small: true
                icon: "playlist"
                label: modelData.name
                onClicked: Nav.open("PlaylistPage", { playlistId: modelData.id, title: modelData.name })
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

        implicitHeight: small ? 44 : 52

        Rectangle {
            anchors.fill: parent
            radius: height / 2
            color: item.selected ? Theme.secondaryContainer : "transparent"
            Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
            StateLayer {
                radius: parent.radius
                color: item.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                onClicked: item.clicked()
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
