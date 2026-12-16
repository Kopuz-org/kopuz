import QtQuick

Tile {
    id: tile
    required property var entry
    property bool radio: false
    readonly property bool song: !!entry.key
    readonly property bool playlist: !!entry.name
    title: entry.name || entry.title || ""
    subtitle: playlist ? Api.t("track_count", { count: entry.trackKeys?.length || 0 }) : entry.artist || ""
    icon: playlist ? "playlist" : song ? "note" : "album"
    tintTitle: playlist
    artwork: entry.artwork || null
    playing: !radio && (playlist ? Store.queueContext.playlist?.id === entry.id
        : song ? Store.track?.key === entry.key : Store.track?.albumId === entry.id)
    onOpen: {
        if (radio) play()
        else if (playlist) Nav.open("PlaylistPage", { playlistId: entry.id, title: entry.name })
        else if (!song) Nav.openAlbum(entry.id, entry.title)
        else if (entry.albumId) Nav.openAlbum(entry.albumId, entry.album || "")
        else Nav.openArtistOf(entry)
    }
    onPlay: {
        if (radio) Store.play({ trackRadio: { key: entry.key } })
        else if (playlist) Store.play({ playlist: { id: entry.id } })
        else if (song) Store.playTracks([entry], 0)
        else Store.play({ album: { id: entry.id } })
    }
    onMenu: (x, y) => {
        const entries = playlist ? Nav.playlistMenu(entry) : song || entry.via
            ? Nav.trackMenu(entry.via || entry, () => tile.playOrPause()) : Nav.albumMenu(entry)
        Nav.menu(entries, tile, x, y)
    }
}
