import QtQuick

PagedGrid {
    id: grid
    property string search
    property string folderId
    readonly property var folder: Store.playlistFolders.find(item => item.id === folderId) || null
    readonly property var sort: Nav.librarySort.playlists
    readonly property int playlistCount: rows.filter(item => !item.folder).length
    facet: "playlists"
    localRows: {
        const byId = new Map(Store.playlists.map(item => [item.id, item]))
        const children = item => (item.playlistIds || []).map(id => byId.get(id)).filter(Boolean)
        if (folderId)
            return folder ? children(folder) : []
        const query = search.trim().toLowerCase()
        const matches = item => item.name.toLowerCase().includes(query)
        const filed = new Set()
        const folders = []
        if (Store.capabilities.folders) {
            for (const item of Store.playlistFolders) {
                for (const id of item.playlistIds || [])
                    filed.add(id)
                if (!matches(item))
                    continue
                const nested = children(item)
                const keys = []
                for (const playlist of nested)
                    for (const key of playlist.trackKeys || [])
                        keys.push(key)
                folders.push(Object.assign({}, item, { folder: true, selectionId: "folder:" + item.id,
                    artwork: nested.length ? nested[0].artwork : null, trackKeys: keys }))
            }
        }
        const loose = Store.playlists.filter(item => (query || !filed.has(item.id)) && matches(item))
        const size = item => (item.playlistIds || item.trackKeys || []).length
        const compare = (a, b) => ((sort.field === "tracks" ? size(a) - size(b) : 0)
            || a.name.localeCompare(b.name)) * (sort.descending ? -1 : 1)
        return folders.sort(compare).concat(loose.sort(compare))
    }
    onSearchChanged: selection.clear()
    onSortChanged: selection.clear()
    delegate: Item {
        id: cell
        required property int index
        required property var modelData
        width: grid.cellWidth
        height: grid.cellHeight
        Tile {
            id: tile
            anchors.horizontalCenter: parent.horizontalCenter
            width: parent.width - Theme.spacing.large
            listed: true
            position: cell.index
            selection: grid.selection
            asRow: grid.asRow
            title: cell.modelData.name
            subtitle: {
                const item = cell.modelData
                if (item.folder)
                    return Api.t("playlist_folder_count", { count: (item.playlistIds || []).length })
                const detail = Api.t("playlist_track_count", { count: (item.trackKeys || []).length })
                const label = Store.capabilities.folders ? detail : Api.t("server_playlist_detail", { detail })
                if (!Store.capabilities.downloads || !item.trackKeys?.length)
                    return label
                return item.trackKeys.every(key => Store.downloads.has(key)) ? label + " · " + Api.t("offline_mark") : label
            }
            artwork: cell.modelData.artwork || null
            icon: cell.modelData.folder ? "folder" : "playlist"
            playable: !cell.modelData.folder
            playing: playable && Store.queueContext.playlist?.id === cell.modelData.id
            onOpen: cell.modelData.folder ? Nav.open("PlaylistFolderPage", { folderId: cell.modelData.id })
                : Nav.open("PlaylistPage", { playlistId: cell.modelData.id, title: cell.modelData.name })
            onPlay: Store.play({ playlist: { id: cell.modelData.id } })
            onMenu: (x, y) => Nav.menu(grid.selection.singleMenu(cell.modelData), tile, x, y)
        }
        DownloadToggle {
            anchors.top: tile.asRow ? undefined : tile.top
            anchors.verticalCenter: tile.asRow ? tile.verticalCenter : undefined
            anchors.left: tile.asRow ? undefined : tile.left
            anchors.right: tile.asRow ? tile.right : undefined
            anchors.topMargin: tile.asRow ? 0 : (tile.framed ? 8 : 0) + (tile.selected || tile.playing ? Theme.spacing.extraLarge + Theme.spacing.small * 2 : Theme.spacing.small)
            anchors.leftMargin: tile.asRow ? 0 : (tile.framed ? 8 : 0) + Theme.spacing.small
            anchors.rightMargin: tile.asRow ? (tile.playable ? 88 : 48) : 0
            trackKeys: cell.modelData.folder ? [] : cell.modelData.trackKeys || []
            kind: "tonal"
            size: Theme.spacing.extraLarge
        }
    }
}
