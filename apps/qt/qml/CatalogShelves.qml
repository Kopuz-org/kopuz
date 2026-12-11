import QtQuick
import QtQuick.Layouts

/// A source's shelves as the source lays them out: carousels of tiles, or songs.
ColumnLayout {
    id: shelves
    property var model: []

    Layout.fillWidth: true
    spacing: 32

    Repeater {
        model: shelves.model
        delegate: Loader {
            required property var modelData
            Layout.fillWidth: true
            readonly property bool songs: modelData.layout === "SHELF_LAYOUT_LIST" || modelData.layout === "SHELF_LAYOUT_TRACK_GRID"
                || (modelData.items || []).every(item => item.kind === "CATALOG_ITEM_TRACK")
            sourceComponent: songs ? songShelf : tileShelf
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
                required property var modelData
                width: 168
                title: modelData.title
                subtitle: modelData.subtitle || ""
                artwork: modelData.artwork || null
                round: modelData.kind === "CATALOG_ITEM_ARTIST"
                icon: modelData.kind === "CATALOG_ITEM_ARTIST" ? "person" : modelData.kind === "CATALOG_ITEM_PLAYLIST" ? "playlist" : "album"
                playable: modelData.kind === "CATALOG_ITEM_ALBUM" || modelData.kind === "CATALOG_ITEM_PLAYLIST" || !!modelData.track
                onOpen: Nav.openItem(modelData)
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
            Text {
                Layout.leftMargin: Theme.spacing.extraLarge
                text: shelf.title
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.title
                font.weight: Font.Bold
            }
            TrackColumn {
                tracks: (shelf.items || []).filter(item => item.track).map(item => item.track).slice(0, 10)
            }
        }
    }
}
