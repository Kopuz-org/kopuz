import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

Rectangle {
    id: sidebar
    implicitWidth: 200
    color: Theme.surface

    readonly property var entries: Nav.visibleDestinations.filter(item => item.id !== "search")
    readonly property var browse: (Store.capabilities.pages || [])
        .filter(page => !(page.label && page.label.value === "home"))

    function selected(entry) {
        if (entry.id === "playlists" || entry.id === "favorites")
            return Nav.section === "library" && Nav.libraryTab === entry.id
        if (entry.id === "library")
            return Nav.section === "library" && Nav.libraryTab !== "playlists" && Nav.libraryTab !== "favorites"
        return Nav.section === entry.id
    }

    function open(entry) {
        Nav.destination(entry.id)
    }

    Rectangle {
        anchors.right: parent.right
        width: 1
        height: parent.height
        color: Theme.outlineVariant
    }

    Flickable {
        id: scroller
        anchors.fill: parent
        anchors.rightMargin: 1
        contentHeight: column.implicitHeight + 16
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        property Wheel wheel: Wheel { flick: scroller }
        Controls.ScrollBar.vertical: ThemedScrollBar {}

        ColumnLayout {
            id: column
            x: 8
            y: 10
            width: scroller.width - 16
            spacing: 2

            SearchTrigger {
                Layout.fillWidth: true
                Layout.bottomMargin: Theme.spacing.small
            }
            Repeater {
                model: sidebar.entries
                delegate: Place {
                    required property var modelData
                    icon: modelData.icon
                    label: modelData.label
                    selected: sidebar.selected(modelData)
                    onClicked: sidebar.open(modelData)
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

            Rectangle {
                Layout.fillWidth: true
                Layout.topMargin: 8
                Layout.bottomMargin: 8
                implicitHeight: 1
                color: Theme.outlineVariant
            }

            RowLayout {
                Layout.fillWidth: true
                Heading {
                    Layout.fillWidth: true
                    Layout.topMargin: 0
                    text: Api.t("playlists")
                }
                IconButton {
                    id: create
                    icon: "add"
                    size: 24
                    tip: qsTr("New playlist or folder")
                    onClicked: Nav.menu(Nav.createMenu(), create, 0, create.height)
                }
            }
            AppText {
                Layout.fillWidth: true
                Layout.leftMargin: 6
                visible: Store.playlists.length === 0
                text: Api.t("no_playlists_yet")
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.smaller
                wrapMode: Text.Wrap
            }
            Repeater {
                model: Store.sidebarRows
                delegate: Place {
                    id: listed
                    required property var modelData
                    icon: modelData.kind === "playlist" ? "" : Store.rowIcon(modelData)
                    label: Store.rowLabel(modelData)
                    compact: true
                    Layout.leftMargin: modelData.nested ? 16 : 0
                    selected: modelData.kind === "folder" && modelData.open
                    onClicked: Store.rowOpen(modelData)
                    onMenu: (x, y) => Nav.menu(Store.rowMenu(modelData), listed, x, y)
                    PlaylistDrop { playlist: listed.modelData.playlist || null }
                }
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
        property string icon
        property string label
        property bool selected: false
        property bool compact: false
        signal clicked
        signal menu(real x, real y)

        Layout.fillWidth: true
        implicitHeight: compact ? 30 : 34

        Rectangle {
            anchors.fill: parent
            radius: Theme.rounding.normal
            color: row.selected ? Theme.surfaceContainerHigh : "transparent"
            StateLayer {
                radius: parent.radius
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
            anchors.leftMargin: 10
            anchors.rightMargin: 8
            spacing: 10
            Icon {
                visible: row.icon.length > 0
                name: row.icon
                size: 16
                color: row.selected ? Theme.m3onSurface : Theme.m3onSurfaceVariant
            }
            AppText {
                Layout.fillWidth: true
                text: row.label
                color: row.selected ? Theme.m3onSurface : row.compact ? Theme.m3onSurfaceVariant : Theme.alpha(Theme.m3onSurface, 0.85)
                font.pixelSize: row.compact ? Theme.font.smaller : Theme.font.normal
                font.weight: row.selected ? Font.DemiBold : Font.Medium
                elide: Text.ElideRight
            }
        }
    }
}
