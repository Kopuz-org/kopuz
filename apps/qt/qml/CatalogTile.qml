import QtQuick

Tile {
    id: tile
    required property var modelData
    property bool searching: false
    readonly property bool album: modelData.kind === "CATALOG_ITEM_ALBUM"
    readonly property bool playlist: modelData.kind === "CATALOG_ITEM_PLAYLIST"
    readonly property bool pending: !!modelData.id && Store.catalogPending === modelData.id
    title: modelData.title || ""
    subtitle: modelData.subtitle || ""
    artwork: modelData.artwork || null
    round: modelData.kind === "CATALOG_ITEM_ARTIST"
    icon: round ? "person" : playlist ? "playlist" : "album"
    playable: !!modelData.track || album || playlist
    playing: modelData.track ? modelData.track.key === Store.track?.key
        : !!modelData.id && (Store.catalogPlaying === modelData.id
            || (album && Store.playingAlbum(modelData.id)) || (round && Store.playingArtist(modelData.id))
            || (playlist && Store.queueContext.playlist?.id === modelData.id))
    Timer {
        interval: 250
        running: tile.hovered && (tile.album || tile.playlist) && !!tile.modelData.id
        onTriggered: CatalogCache.get(tile.modelData.kind, tile.modelData.id)
    }
    onOpen: {
        if (modelData.track)
            playOrPause()
        else if (album)
            Nav.openAlbum(modelData.id, title)
        else
            Nav.openItem(modelData)
    }
    hasMenu: !!modelData.track || !!modelData.webUrl || Nav.catalogEntries(modelData.actions).length > 0
    onMenu: (x, y) => Nav.menu(Nav.catalogMenu(modelData, false), tile, x, y)
    onPlay: {
        if (pending)
            return
        if (!modelData.track)
            Store.playCatalog(modelData)
        else if (modelData.kind !== "CATALOG_ITEM_EPISODE" && (searching ? Store.capabilities.searchRadio : Store.capabilities.trackRadio))
            Store.play({ trackRadio: { key: modelData.track.key } })
        else
            Store.playTracks([modelData.track], 0)
    }
    Loading {
        visible: tile.pending
        anchors.centerIn: parent
        size: Theme.spacing.extraLarge
    }
    Rectangle {
        visible: !!tile.modelData.explicit && !tile.asRow
        anchors.left: parent.left
        anchors.top: parent.top
        anchors.topMargin: (tile.framed ? 8 : 0) + (tile.selected || tile.playing ? Theme.spacing.extraLarge + Theme.spacing.small * 2 : Theme.spacing.small)
        anchors.leftMargin: (tile.framed ? 8 : 0) + Theme.spacing.small
        radius: Theme.material ? Theme.corner(4) : Theme.rounding.small
        color: Theme.material ? Theme.secondaryContainer : Theme.surfaceContainerHighest
        implicitWidth: badge.implicitWidth + Theme.spacing.small
        implicitHeight: badge.implicitHeight
        Accessible.name: Api.t("explicit")
        AppText {
            color: Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurface
            id: badge
            anchors.centerIn: parent
            text: Api.t("explicit").slice(0, 1)
            font.weight: Theme.weighted(Font.Bold, Theme.font.smaller)
            font.pixelSize: Theme.font.smaller
        }
    }
}
