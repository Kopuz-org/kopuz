import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: shelves
    property var model: []

    Layout.fillWidth: true
    spacing: 32

    Repeater {
        model: shelves.model
        delegate: Loader {
            required property var modelData
            readonly property var items: modelData.items || []
            visible: items.length > 0
            Layout.fillWidth: true
            readonly property bool songs: items.length > 0 && (
                modelData.layout === "SHELF_LAYOUT_TRACK_GRID"
                || (modelData.layout === "SHELF_LAYOUT_LIST" && items.some(item => !!item.track))
                || items.every(item => item.kind === "CATALOG_ITEM_TRACK")
            )
            sourceComponent: !visible ? null : songs ? songShelf : tileShelf
            property var shelf: modelData
        }
    }

    Component {
        id: tileShelf
        Shelf {
            title: shelf.title
            strapline: shelf.strapline || ""
            model: shelf.items || []
            tileWidth: 168
            delegate: Tile {
                id: catalogTile
                required property var modelData
                implicitWidth: 168
                title: modelData.title
                subtitle: modelData.subtitle || ""
                artwork: modelData.artwork || null
                round: modelData.kind === "CATALOG_ITEM_ARTIST"
                icon: modelData.kind === "CATALOG_ITEM_ARTIST" ? "person" : modelData.kind === "CATALOG_ITEM_PLAYLIST" ? "playlist" : "album"
                playable: modelData.kind === "CATALOG_ITEM_ALBUM" || modelData.kind === "CATALOG_ITEM_PLAYLIST" || !!modelData.track
                onOpen: Nav.openItem(modelData)
                onMenu: (x, y) => Nav.menu(Nav.catalogMenu(modelData), catalogTile, x, y)
                onPlay: {
                    if (modelData.track)
                        Store.playTracks([modelData.track], 0)
                    else if (modelData.kind === "CATALOG_ITEM_ALBUM")
                        Store.play({ album: { id: modelData.id } })
                    else
                        Store.play({ playlist: { id: modelData.id } })
                }
            }
        }
    }

    Component {
        id: songShelf
        ColumnLayout {
            spacing: 8
            AppText {
                Layout.leftMargin: Theme.spacing.extraLarge
                text: shelf.title
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.title
                font.weight: Font.Bold
            }
            TrackColumn {
                readonly property var songs: (shelf.items || []).filter(item => item.track).slice(0, 10)
                tracks: songs.map(item => item.track)
                actions: songs.map(item => item.actions || null)
            }
        }
    }
}
