import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Item {
    id: page
    property string tab: Nav.libraryTab
    onTabChanged: Nav.libraryTab = tab

    readonly property var songSort: Nav.librarySort.songs
    readonly property var albumSort: Nav.librarySort.albums
    readonly property var artistSort: Nav.librarySort.artists
    readonly property var songFilter: Object.assign(page.search ? { search: page.search } : {}, { sort: songSort.sort, reverse: !!songSort.reverse })
    readonly property var albumQuery: Object.assign(page.search ? { search: page.search } : {}, { sort: [{ field: albumSort.field, descending: !!albumSort.descending }] })
    readonly property var artistQuery: Object.assign(page.search ? { search: page.search } : {}, { sort: [{ field: artistSort.field, descending: !!artistSort.descending }] })
    readonly property string sortKind: tab === "songs" || tab === "favorites" ? "songs" : tab === "albums" || tab === "artists" ? tab : ""

    readonly property var sortOptions: ({
        songs: [
            { label: Api.t("title"), value: { sort: "TRACK_SORT_TITLE", reverse: false } },
            { label: Api.t("artist"), value: { sort: "TRACK_SORT_ARTIST", reverse: false } },
            { label: Api.t("album"), value: { sort: "TRACK_SORT_ALBUM", reverse: false } },
            { label: Api.t("recently_added"), value: { sort: "TRACK_SORT_DATE_ADDED", reverse: true } },
            { label: qsTr("Most Played"), value: { sort: "TRACK_SORT_PLAY_COUNT", reverse: true } }
        ],
        albums: [
            { label: Api.t("artist"), value: { field: "ALBUM_ORDER_FIELD_ARTIST", descending: false } },
            { label: Api.t("title"), value: { field: "ALBUM_ORDER_FIELD_TITLE", descending: false } },
            { label: Api.t("listening_year"), value: { field: "ALBUM_ORDER_FIELD_YEAR", descending: true } },
            { label: Api.t("genre"), value: { field: "ALBUM_ORDER_FIELD_GENRE", descending: false } },
            { label: Api.t("recently_added"), value: { field: "ALBUM_ORDER_FIELD_RECENTLY_ADDED", descending: true } },
            { label: qsTr("Recently Played"), value: { field: "ALBUM_ORDER_FIELD_LAST_PLAYED", descending: true } },
            { label: qsTr("Most Songs"), value: { field: "ALBUM_ORDER_FIELD_TRACK_COUNT", descending: true } }
        ],
        artists: [
            { label: Api.t("source_name"), value: { field: "ARTIST_ORDER_FIELD_NAME", descending: false } },
            { label: qsTr("Most Songs"), value: { field: "ARTIST_ORDER_FIELD_TRACK_COUNT", descending: true } },
            { label: qsTr("Most Albums"), value: { field: "ARTIST_ORDER_FIELD_ALBUM_COUNT", descending: true } }
        ]
    })
    function sameSort(a, b) {
        return (a.sort || a.field) === (b.sort || b.field)
    }
    function sortMenu() {
        const current = Nav.librarySort[sortKind]
        const entries = sortOptions[sortKind].map(option => ({
            label: option.label,
            checked: sameSort(option.value, current),
            action: () => Nav.setLibrarySort(sortKind, option.value)
        }))
        const reversed = sortKind === "songs" ? !!current.reverse : !!current.descending
        entries.push({ divider: true }, {
            label: qsTr("Reverse Order"), icon: "swap_vert", checked: reversed,
            action: () => Nav.setLibrarySort(sortKind, sortKind === "songs" ? { sort: current.sort, reverse: !reversed } : { field: current.field, descending: !reversed })
        })
        return entries
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 16

        PageHeader {
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spacing.extraLarge
            Layout.rightMargin: Theme.spacing.extraLarge
            Layout.topMargin: Theme.spacing.extraLarge
            title: Api.t("library")

            Dropdown {
                id: sortButton
                visible: page.sortKind !== ""
                text: {
                    if (!page.sortKind)
                        return ""
                    const option = page.sortOptions[page.sortKind].find(item => page.sameSort(item.value, Nav.librarySort[page.sortKind]))
                    return qsTr("Sort: %1").arg(option ? option.label : "")
                }
                onClicked: Nav.menu(page.sortMenu(), sortButton, 0, sortButton.height + 4)
            }
            SearchBar {
                id: filterField
                Layout.preferredWidth: 260
                placeholder: qsTr("Filter")
                onTextChanged: filterDelay.restart()
            }
            Item {
                id: refresh
                readonly property string kind: Store.capabilities.scanFolders ? "JOB_KIND_SCAN" : Store.capabilities.sync ? "JOB_KIND_LIBRARY_SYNC" : ""
                readonly property bool running: Object.values(Store.jobs).some(job => job.kind === kind)
                visible: kind !== ""
                implicitWidth: 40
                implicitHeight: 40
                IconButton {
                    anchors.fill: parent
                    visible: !refresh.running
                    icon: refresh.kind === "JOB_KIND_SCAN" ? "refresh" : "sync"
                    kind: "tonal"
                    tip: refresh.kind === "JOB_KIND_SCAN" ? qsTr("Scan Library") : qsTr("Sync with the Server")
                    onClicked: Store.startJob(refresh.kind)
                }
                Loading {
                    anchors.centerIn: parent
                    visible: refresh.running
                    size: 22
                }
            }
        }

        Flow {
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spacing.extraLarge
            Layout.rightMargin: Theme.spacing.extraLarge
            spacing: 8
            Repeater {
                model: [
                    { id: "songs", label: Api.t("search_filter_songs") },
                    { id: "favorites", label: Api.t("favorites") },
                    { id: "albums", label: Api.t("albums") },
                    { id: "artists", label: Api.t("artists") },
                    { id: "playlists", label: Api.t("playlists") },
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
    readonly property string hint: Store.capabilities.scanFolders ? qsTr("Add a music folder in Settings, then scan it.") : Store.capabilities.sync ? qsTr("Sync with the server to bring your music in.") : qsTr("Your music will show up here.")
    readonly property string hintAction: Store.capabilities.scanFolders ? qsTr("Choose Folders") : Store.capabilities.sync ? qsTr("Sync Now") : ""
    function runHint() {
        if (Store.capabilities.scanFolders) {
            Nav.settings = "sources"
            Nav.go("settings")
        } else if (Store.capabilities.sync) {
            Store.startJob("JOB_KIND_LIBRARY_SYNC")
        }
    }
    function noMatch(what) {
        return qsTr("No %1 match “%2”").arg(what).arg(page.search)
    }
    readonly property bool canCreatePlaylists: !!Store.capabilities.playlists && Store.capabilities.playlists !== "PLAYLIST_CAPABILITY_NONE"
    function clearFilter() {
        filterField.text = ""
        page.search = ""
    }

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
            emptyIcon: "note"
            emptyTitle: page.search ? page.noMatch(Api.t("songs")) : qsTr("No songs yet")
            emptyDetail: page.search ? "" : page.hint
            emptyActionLabel: page.search ? qsTr("Clear Filter") : page.hintAction
            onEmptyAction: page.search ? page.clearFilter() : page.runHint()
            call: "GetTracks"
            request: ({ filter: page.songFilter })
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
                selection: ListView.view.selection
                onPlay: Store.play({ filter: page.songFilter }, index)
                onMenu: (x, y) => Nav.menu(Nav.trackMenu(modelData, () => song.play()), song, x, y)
            }
        }
    }

    Component {
        id: favorites
        PagedList {
            emptyIcon: "favorite_border"
            emptyTitle: page.search ? page.noMatch(qsTr("favorites")) : qsTr("No favorites yet")
            emptyDetail: page.search ? "" : qsTr("Tap the heart on a song to keep it here.")
            emptyActionLabel: page.search ? qsTr("Clear Filter") : ""
            onEmptyAction: page.search ? page.clearFilter() : {}
            readonly property var filter: Object.assign({}, page.songFilter, { favorite: true })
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
                selection: ListView.view.selection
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
            emptyIcon: "album"
            emptyTitle: page.search ? page.noMatch(qsTr("albums")) : qsTr("No albums yet")
            emptyDetail: page.search ? "" : page.hint
            emptyActionLabel: page.search ? qsTr("Clear Filter") : page.hintAction
            onEmptyAction: page.search ? page.clearFilter() : page.runHint()
            call: "GetAlbums"
            lettersCall: page.search || ["ALBUM_ORDER_FIELD_ARTIST", "ALBUM_ORDER_FIELD_TITLE"].indexOf(page.albumSort.field) < 0 ? "" : "GetAlbumLetters"
            request: ({ query: page.albumQuery })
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
                    asRow: UiPrefs.table
                }
            }
        }
    }

    Component {
        id: artists
        PagedGrid {
            call: "GetArtists"
            emptyIcon: "person"
            emptyTitle: page.search ? page.noMatch(qsTr("artists")) : qsTr("No artists yet")
            emptyDetail: page.search ? "" : page.hint
            emptyActionLabel: page.search ? qsTr("Clear Filter") : page.hintAction
            onEmptyAction: page.search ? page.clearFilter() : page.runHint()
            lettersCall: page.search || page.artistSort.field !== "ARTIST_ORDER_FIELD_NAME" ? "" : "GetArtistLetters"
            request: ({ query: page.artistQuery })
            items: reply => reply.artists || []
            stamp: Store.generation("TABLE_ARTISTS")
            onRowsChanged: {
                const missing = rows.filter(artist => !artist.artwork && !Store.askedArtwork[artist.key]).map(artist => artist.key)
                if (missing.length === 0)
                    return
                for (const key of missing)
                    Store.askedArtwork[key] = true
                Api.call("RefreshArtistArtwork", { keys: missing }, () => {}, () => {})
            }
            delegate: Item {
                required property var modelData
                width: GridView.view.cellWidth
                height: GridView.view.cellHeight
                Tile {
                    id: artistTile
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: parent.width - 18
                    asRow: UiPrefs.table
                    title: modelData.name
                    subtitle: modelData.albumCount ? Api.plural(qsTr("%1 album"), qsTr("%1 albums"), modelData.albumCount) : Api.plural(qsTr("%1 song"), qsTr("%1 songs"), modelData.trackCount)
                    artwork: modelData.artwork || null
                    round: true
                    icon: "person"
                    onOpen: Nav.openArtist(modelData.key, modelData.name)
                    onPlay: Store.play({ artistKey: modelData.key })
                    onMenu: (x, y) => Nav.menu(Nav.artistMenu(modelData), artistTile, x, y)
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
            cellWidth: UiPrefs.table ? width - leftMargin - rightMargin : Math.floor((width - leftMargin - rightMargin) / Math.max(1, Math.floor((width - leftMargin - rightMargin) / UiPrefs.tileWidth)))
            cellHeight: UiPrefs.table ? (UiPrefs.compact ? 48 : 64) : cellWidth + 54
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            property Wheel wheel: Wheel { flick: grid }
            ScrollBar.vertical: ThemedScrollBar {}
            activeFocusOnTab: true
            highlight: FocusHighlight { view: grid }
            Keys.onShortcutOverride: event => event.accepted = (event.key === Qt.Key_Left || event.key === Qt.Key_Right) && event.modifiers === Qt.NoModifier
            Keys.onReturnPressed: event => Nav.activateRow(currentItem, event.modifiers)
            Keys.onEnterPressed: event => Nav.activateRow(currentItem, event.modifiers)
            Keys.onMenuPressed: Nav.rowMenu(currentItem)
            delegate: Item {
                required property var modelData
                width: grid.cellWidth
                height: grid.cellHeight
                Tile {
                    id: playlistTile
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: parent.width - 18
                    asRow: UiPrefs.table
                    title: modelData.name
                    subtitle: Api.plural(qsTr("%1 song"), qsTr("%1 songs"), (modelData.trackKeys || []).length)
                    artwork: modelData.artwork || null
                    icon: "playlist"
                    onOpen: Nav.open("PlaylistPage", { playlistId: modelData.id, title: modelData.name })
                    onPlay: Store.play({ playlist: { id: modelData.id } })
                    onMenu: (x, y) => Nav.menu(Nav.playlistMenu(modelData), playlistTile, x, y)
                }
            }

            EmptyState {
                id: noPlaylists
                parent: grid
                anchors.centerIn: parent
                visible: grid.shown.length === 0
                icon: "playlist"
                title: page.search ? page.noMatch(qsTr("playlists")) : qsTr("No playlists yet")
                detail: page.search ? "" : page.canCreatePlaylists ? qsTr("Make one to gather songs you want together.") : ""
                actionLabel: page.search ? qsTr("Clear Filter") : page.canCreatePlaylists ? qsTr("New Playlist") : ""
                onAction: page.search ? page.clearFilter() : Nav.menu(Nav.createMenu(), noPlaylists, noPlaylists.width / 2, noPlaylists.height)
            }
        }
    }
}
