import QtQuick

/// An album as a tile: opens on click, plays from its button, and offers a menu.
Tile {
    id: tile
    required property var modelData
    width: 176
    title: modelData.title
    subtitle: modelData.artist
    artwork: modelData.artwork || null
    onOpen: Nav.openAlbum(modelData.id, modelData.title)
    onPlay: Store.play({ album: { id: modelData.id } })
    onMenu: (x, y) => Nav.menu(Nav.albumMenu(modelData), tile, x, y)
}
