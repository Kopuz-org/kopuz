import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

/// The library: songs, favorites, albums, artists, playlists, genres and folders, each a chip
/// under the title.
Item {
    id: page
    property string tab: Nav.libraryTab
    onTabChanged: Nav.libraryTab = tab

    ColumnLayout {
        anchors.fill: parent
        spacing: 16

        PageHeader {
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spacing.extraLarge
            Layout.rightMargin: Theme.spacing.extraLarge
            Layout.topMargin: Theme.spacing.extraLarge
            title: qsTr("Library")

            SearchBar {
                id: filterField
                Layout.preferredWidth: 260
                placeholder: qsTr("Filter")
                onTextChanged: filterDelay.restart()
            }
        }

        Row {
            Layout.leftMargin: Theme.spacing.extraLarge
            spacing: 8
            Repeater {
                model: [
                    { id: "songs", label: qsTr("Songs") },
                    { id: "favorites", label: qsTr("Favorites") },
                    { id: "albums", label: qsTr("Albums") },
                    { id: "artists", label: qsTr("Artists") },
                    { id: "playlists", label: qsTr("Playlists") },
                    { id: "genres", label: qsTr("Genres") }
                ].concat(Store.capabilities.scanFolders ? [{ id: "folders", label: qsTr("Folders") }] : [])
                delegate: Chip {
                    required property var modelData
                    text: modelData.label
                    selected: page.tab === modelData.id
                    onClicked: page.tab = modelData.id
                }
            }
        }

        Loader {
            Layout.fillWidth: true
            Layout.fillHeight: true
            sourceComponent: ({ songs: songs, favorites: favorites, albums: albums, artists: artists, playlists: playlists, genres: genres, folders: folders })[page.tab] || songs
        }
    }

    Timer {
        id: filterDelay
        interval: 250
        onTriggered: page.search = filterField.text.trim()
    }
    property string search: ""

    Component {
        id: tableHead
        TrackHeader {
            width: ListView.view.width - 2 * Theme.spacing.large
            x: Theme.spacing.large
        }
    }

    Component {
        id: songs
        PagedList {
            call: "GetTracks"
            request: { "filter": page.search ? { "search": page.search, "sort": "TRACK_SORT_TITLE" } : { "sort": "TRACK_SORT_TITLE" } }
            items: reply => reply.items || []
            stamp: Store.generation("TABLE_TRACKS")
            header: Theme.material ? null : tableHead
            delegate: TrackRow {
                id: song
                required property var modelData
                required property int index
                width: ListView.view.width - 2 * Theme.spacing.large
                x: Theme.spacing.large
                track: modelData
                position: index
                onPlay: Store.play({ filter: page.search ? { search: page.search, sort: "TRACK_SORT_TITLE" } : { sort: "TRACK_SORT_TITLE" } }, index)
                onMenu: (x, y) => Nav.menu(Nav.trackMenu(modelData, () => song.play()), song, x, y)
            }
        }
    }

    Component {
        id: favorites
        PagedList {
            readonly property var filter: page.search ? { search: page.search, favorite: true, sort: "TRACK_SORT_TITLE" } : { favorite: true, sort: "TRACK_SORT_TITLE" }
            call: "GetTracks"
            request: ({ filter: filter })
            items: reply => reply.items || []
            stamp: Store.generation("TABLE_TRACKS") + Store.generation("TABLE_FAVORITES")
            header: Theme.material ? null : tableHead
            delegate: TrackRow {
                id: liked
                required property var modelData
                required property int index
                width: ListView.view.width - 2 * Theme.spacing.large
                x: Theme.spacing.large
                track: modelData
                position: index
                onPlay: Store.play({ filter: liked.ListView.view.filter }, index)
                onMenu: (x, y) => Nav.menu(Nav.trackMenu(modelData, () => liked.play()), liked, x, y)
            }
        }
    }

    Component {
        id: genres
        GenreGrid {
            search: page.search
        }
    }

    Component {
        id: folders
        FolderView {}
    }

    Component {
        id: albums
        PagedGrid {
            call: "GetAlbums"
            request: { "query": page.search ? { "search": page.search, "sort": [{ "field": "ALBUM_ORDER_FIELD_ARTIST" }] } : { "sort": [{ "field": "ALBUM_ORDER_FIELD_ARTIST" }] } }
            items: reply => reply.albums || []
            stamp: Store.generation("TABLE_ALBUMS")
            delegate: Item {
                required property var modelData
                width: GridView.view.cellWidth
                height: GridView.view.cellHeight
                AlbumTile {
                    modelData: parent.modelData
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: parent.width - 18
                }
            }
        }
    }

    Component {
        id: artists
        PagedGrid {
            call: "GetArtists"
            request: { "query": page.search ? { "search": page.search, "sort": [{ "field": "ARTIST_ORDER_FIELD_NAME" }] } : { "sort": [{ "field": "ARTIST_ORDER_FIELD_NAME" }] } }
            items: reply => reply.artists || []
            stamp: Store.generation("TABLE_ARTISTS")
            delegate: Item {
                required property var modelData
                width: GridView.view.cellWidth
                height: GridView.view.cellHeight
                Tile {
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: parent.width - 18
                    title: modelData.name
                    subtitle: modelData.albumCount ? Api.plural(qsTr("%1 album"), qsTr("%1 albums"), modelData.albumCount) : Api.plural(qsTr("%1 song"), qsTr("%1 songs"), modelData.trackCount)
                    artwork: modelData.artwork || null
                    round: true
                    icon: "person"
                    onOpen: Nav.openArtist(modelData.key, modelData.name)
                    onPlay: Store.play({ artistKey: modelData.key })
                }
            }
        }
    }

    Component {
        id: playlists
        GridView {
            id: grid
            readonly property var shown: page.search ? Store.playlists.filter(item => item.name.toLowerCase().indexOf(page.search.toLowerCase()) >= 0) : Store.playlists
            model: shown
            leftMargin: Theme.spacing.large
            rightMargin: Theme.spacing.large
            bottomMargin: 24
            cellWidth: Math.floor((width - leftMargin - rightMargin) / Math.max(1, Math.floor((width - leftMargin - rightMargin) / 196)))
            cellHeight: cellWidth + 54
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            property Wheel wheel: Wheel { flick: grid }
            delegate: Item {
                required property var modelData
                width: grid.cellWidth
                height: grid.cellHeight
                Tile {
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: parent.width - 18
                    title: modelData.name
                    subtitle: Api.plural(qsTr("%1 song"), qsTr("%1 songs"), (modelData.trackKeys || []).length)
                    artwork: modelData.artwork || null
                    icon: "playlist"
                    onOpen: Nav.open("PlaylistPage", { playlistId: modelData.id, title: modelData.name })
                    onPlay: Store.play({ playlist: { id: modelData.id } })
                }
            }
        }
    }
}
