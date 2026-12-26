import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Kopuz as App

Item {
    id: page
    readonly property bool compact: height < Theme.minimumPageWidth * 0.8
    onCompactChanged: if (!compact) filterDialog.close()
    readonly property string tab: Nav.libraryTab
    readonly property bool liked: tab === "favorites"
    readonly property var songSort: liked ? Nav.librarySort.favorites : Nav.librarySort.songs
    readonly property var albumSort: Nav.librarySort.albums
    readonly property var artistSort: Nav.librarySort.artists
    readonly property var songFilter: Object.assign({}, filters.trackFilter, songSort.local ? {} : songSort)
    readonly property bool whole: !!filters.filters.folder || table.whole
    readonly property bool queued: {
        // The daemon names no context for a plain list of songs. jumpOr checks the song itself.
        if (whole)
            return !Object.keys(Store.queueContext).length && !!view?.rows && Store.queueLength === view.rows.length
        const current = Store.queueContext.filter
        if (!current)
            return false
        const normalized = value => {
            const out = {}
            for (const key of Object.keys(value).sort()) {
                const item = Array.isArray(value[key]) ? value[key].map(normalized) : value[key]
                if (item && item !== "TRACK_SORT_UNSPECIFIED" && item.length !== 0)
                    out[key] = item
            }
            return out
        }
        return JSON.stringify(normalized(current)) === JSON.stringify(normalized(songFilter))
    }

    property alias layoutTable: table
    TrackTable {
        id: table
        objectName: "libraryTable"
        facet: page.tab
        selection: filters.tracks && page.view ? page.view.selection : null
        rows: filters.tracks && page.view ? page.view.loadedRows || [] : []
        available: page.width - 2 * Theme.spacing.large
    }

    function viewMenu() {
        if (filters.tracks)
            return table.menu()
        const entries = ["grid", "table"].map(value => ({
            label: Api.t(value === "grid" ? "view_grid" : "view_list"),
            disabled: UiPrefs.locked("view"),
            checked: (value === "table") === !!view.asRow,
            action: () => UiPrefs.setFacet(page.tab, { view: value })
        }))
        if (!view.asRow) {
            entries.push({ divider: true })
            for (const size of ["small", "medium", "large"])
                entries.push({ label: Api.t("library_tile_" + size),
                    disabled: UiPrefs.locked("tileSize"),
                    checked: size === view.tileSize,
                    action: () => UiPrefs.setFacet(page.tab, { tileSize: size }) })
        }
        return entries
    }
    readonly property var albumQuery: Object.assign({}, filters.common, { sort: [albumSort] })
    readonly property string search: filters.search
    readonly property var artistQuery: Object.assign(search ? { search } : {}, { sort: [artistSort] })
    readonly property string sortKind: filters.tracks ? "songs" : ["albums", "artists", "playlists"].includes(tab) ? tab : ""
    readonly property var facets: [
        { id: "playlists", icon: "playlist", label: Api.t("playlists") },
        { id: "songs", icon: "note", label: Api.t("tracks") },
        { id: "albums", icon: "album", label: Api.t("albums") },
        { id: "artists", icon: "person", label: Api.t("artists") }
    ]
    readonly property var view: listing.item
    readonly property ScrollEdges scrollEdges: view?.scrollEdges ?? null
    readonly property int total: view ? (tab === "playlists" ? view.playlistCount || 0 : view.total || 0) : 0
    readonly property bool canCycle: visible && !liked && !Nav.nowPlaying && !Nav.openPopups
    function cycle(direction) {
        const index = facets.findIndex(f => f.id === tab)
        const nextTab = facets[(index + direction + facets.length) % facets.length].id
        Nav.libraryView(nextTab, filters.forTab(nextTab))
    }
    Shortcut { sequence: "Ctrl+Tab"; enabled: page.canCycle; onActivated: page.cycle(1) }
    Shortcut { sequence: "Ctrl+Shift+Tab"; enabled: page.canCycle; onActivated: page.cycle(-1) }

    function tabLabel(facet) {
        const count = facet.id === "playlists" ? (Store.playlistsLoaded ? Store.playlists.length : undefined) : filters.counts[facet.id]
        return count === undefined ? facet.label : facet.label + " " + String(count).replace(/\B(?=(\d{3})+(?!\d))/g, "\u2009")
    }

    function play(index, shuffled) {
        const start = () => whole ? Store.playTracks(view.rows, index, shuffled) : Store.play({ filter: songFilter }, index, shuffled)
        if (queued && !shuffled)
            Store.jumpOr(index, view.rows[index]?.key, start)
        else
            start()
    }

    readonly property var sortOptions: ({
        playlists: [
            { label: Api.t("sort_field_name"), value: { field: "name", descending: false } },
            { label: Api.t("sort_field_tracks"), value: { field: "tracks", descending: true } }
        ],
        songs: [
            { label: Api.t("title"), value: { sort: "TRACK_SORT_TITLE", reverse: false } },
            { label: Api.t("artist"), value: { sort: "TRACK_SORT_ARTIST", reverse: false } },
            { label: Api.t("album"), value: { sort: "TRACK_SORT_ALBUM", reverse: false } },
            { label: Api.t("duration"), value: { sort: "TRACK_SORT_FIELDS", sortFields: [{ field: "TRACK_SORT_FIELD_DURATION" }] } },
            { label: Api.t("sort_field_date_added"), value: { sort: "TRACK_SORT_DATE_ADDED", reverse: false } },
            { label: Api.t("library_column_plays"), value: { sort: "TRACK_SORT_PLAY_COUNT", reverse: false } }
        ],
        albums: [
            { label: Api.t("artist"), value: { field: "ALBUM_ORDER_FIELD_ARTIST", descending: false } },
            { label: Api.t("title"), value: { field: "ALBUM_ORDER_FIELD_TITLE", descending: false } },
            { label: Api.t("listening_year"), value: { field: "ALBUM_ORDER_FIELD_YEAR", descending: true } },
            { label: Api.t("genre"), value: { field: "ALBUM_ORDER_FIELD_GENRE", descending: false } },
            { label: Api.t("recently_added"), value: { field: "ALBUM_ORDER_FIELD_RECENTLY_ADDED", descending: true } },
            { label: Api.t("sort_field_last_played"), value: { field: "ALBUM_ORDER_FIELD_LAST_PLAYED", descending: true } },
            { label: Api.t("sort_field_tracks"), value: { field: "ALBUM_ORDER_FIELD_TRACK_COUNT", descending: true } }
        ],
        artists: [
            { label: Api.t("source_name"), value: { field: "ARTIST_ORDER_FIELD_NAME", descending: false } },
            { label: Api.t("sort_field_tracks"), value: { field: "ARTIST_ORDER_FIELD_TRACK_COUNT", descending: true } },
            { label: Api.t("sort_field_albums"), value: { field: "ARTIST_ORDER_FIELD_ALBUM_COUNT", descending: true } }
        ]
    })
    function sameSort(a, b) {
        return !!b && (a.sort || a.field) === (b.sort || b.field)
    }
    function sortMenu() {
        const current = Nav.librarySort[tab] || {}
        const entries = sortOptions[sortKind].map(option => ({
            label: option.label,
            checked: sameSort(option.value, current),
            action: () => {
                if (table.group && table.fields[table.group] !== option.value.sort)
                    table.change({ group: "" })
                Nav.setLibrarySort(page.tab, option.value)
            }
        }))
        const startsDescending = ["TRACK_SORT_DATE_ADDED", "TRACK_SORT_PLAY_COUNT"].includes(current.sort)
        const descending = sortKind === "songs" ? startsDescending !== !!current.reverse : !!current.descending
        entries.push({ divider: true })
        for (const down of [false, true]) {
            entries.push({
                label: Api.t(down ? "sort_descending" : "sort_ascending"),
                checked: descending === down && current.sort !== "TRACK_SORT_UNSPECIFIED",
                action: () => Nav.setLibrarySort(page.tab, page.sortKind === "songs"
                    ? Object.assign({}, current, { reverse: down !== startsDescending }) : { field: current.field, descending: down })
            })
        }
        if (liked)
            entries.push({ label: Api.t("sort_none"), checked: current.sort === "TRACK_SORT_UNSPECIFIED",
                action: () => Nav.setLibrarySort("favorites", { sort: "TRACK_SORT_UNSPECIFIED" }) })
        return entries
    }

    readonly property bool flat: tab === "playlists" && !Store.capabilities.folders && Store.capabilities.albums === "ALBUM_PRESENTATION_REMOTE"
    readonly property string syncKind: liked && Store.capabilities.favoritesSync === "FAVORITES_SYNC_PAGINATED"
        ? "JOB_KIND_FAVORITES_SYNC" : flat ? "JOB_KIND_PLAYLIST_SYNC" : ""
    readonly property string refreshKind: liked ? "" : Store.capabilities.scanFolders ? "JOB_KIND_SCAN" : Store.capabilities.sync ? "JOB_KIND_LIBRARY_SYNC" : ""
    function running(kind) {
        return Object.values(Store.jobs).find(job => job.kind === kind) || null
    }
    readonly property var syncing: running(syncKind)
    readonly property var job: syncing || (refreshKind !== "JOB_KIND_SCAN" ? running(refreshKind) : null)
    readonly property int expected: Number(job?.total || (syncing ? total : 0))
    readonly property string syncSource: tab === "playlists" && !Store.capabilities.folders && Store.capabilities.sync
        && Store.activeSource && Store.activeSource.authenticated && !Store.offline ? Store.activeSource.id : ""
    onSyncSourceChanged: if (syncSource) Store.syncOnce("JOB_KIND_PLAYLIST_SYNC")
    Component.onCompleted: if (syncSource) Store.syncOnce("JOB_KIND_PLAYLIST_SYNC")

    ColumnLayout {
        anchors.fill: parent
        spacing: page.compact ? Theme.unit : Theme.spacing.normal
        PageHeader {
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spacing.extraLarge
            Layout.rightMargin: Theme.spacing.extraLarge
            Layout.topMargin: page.compact ? Theme.spacing.small : Theme.spacing.extraLarge
            title: Api.t(page.liked ? "favorites" : "your_library")
            AppText {
                visible: page.liked || filters.narrowed
                text: Api.t(page.tab === "playlists" ? "playlist_folder_count" : "library_count", { count: page.total })
                color: Theme.m3onSurfaceVariant
            }
            IconButton {
                visible: page.liked && page.total > 0
                icon: "play"
                kind: Theme.material ? "filled" : "standard"
                tip: Api.t("play")
                onClicked: page.play(0, false)
            }
            IconButton {
                visible: page.liked && page.total > 0
                icon: "shuffle"
                kind: Theme.material ? "tonal" : "standard"
                tip: Api.t("shuffle")
                onClicked: page.play(null, true)
            }
            IconButton {
                objectName: "favoritesRadio"
                visible: page.liked && !!Store.capabilities.favoritesPlaylist
                icon: "radio"
                kind: Theme.material ? "tonal" : "standard"
                tip: Api.t("start_radio")
                onClicked: Store.play({ playlistRadio: { id: Store.capabilities.favoritesPlaylist } })
            }
            IconButton {
                visible: page.tab === "playlists" && !!Store.capabilities.folders
                icon: "folder"
                kind: Theme.material ? "tonal" : "standard"
                tip: Api.t("new_folder")
                onClicked: Nav.newPlaylistFolder()
            }
            IconButton {
                visible: page.tab === "playlists" && Store.canEditPlaylists
                icon: "open_new"
                kind: Theme.material ? "tonal" : "standard"
                tip: Api.t("import_playlist")
                onClicked: Nav.importPlaylist("file")
            }
            IconButton {
                visible: page.tab === "playlists" && Store.canEditPlaylists
                icon: "link"
                kind: Theme.material ? "tonal" : "standard"
                tip: Api.t("import_playlist_link")
                onClicked: Nav.importPlaylist("link")
            }
            IconButton {
                visible: page.tab === "playlists" && Store.canEditPlaylists
                icon: "add"
                kind: Theme.material ? "filled" : "standard"
                tip: Api.t("add_playlist")
                onClicked: Nav.newPlaylist([])
            }
            IconButton {
                visible: !page.liked
                icon: "favorite_border"
                kind: Theme.material ? "tonal" : "standard"
                tip: Api.t("favorites")
                onClicked: Nav.openLibrary("favorites")
            }
            IconButton {
                visible: page.refreshKind !== "" && !page.running(page.refreshKind)
                icon: Store.capabilities.scanFolders ? "refresh" : "sync"
                kind: Theme.material ? "tonal" : "standard"
                tip: Api.t(Store.capabilities.scanFolders ? "rescan_library" : "refresh_music_library")
                onClicked: Store.startJob(page.refreshKind)
            }
            Loading {
                visible: !!page.running(page.refreshKind)
                size: Theme.spacing.large
            }
        }
        LinearProgress {
            visible: !!page.job
            Layout.fillWidth: true
            value: page.expected ? Math.min(1, Number(page.job.current || 0) / page.expected) : -1
        }
        RowLayout {
            visible: !!page.syncKind
            Layout.leftMargin: Theme.spacing.extraLarge
            Layout.fillWidth: true
            Layout.rightMargin: Theme.spacing.extraLarge
            Loading { visible: !!page.syncing; size: Theme.font.large }
            Icon { visible: !page.syncing && page.total > 0; name: "check"; size: Theme.font.large; color: Theme.primaryIndicator }
            AppText {
                Layout.fillWidth: true
                color: Theme.m3onSurfaceVariant
                text: Api.t(page.liked ? "job_favorites_sync" : "job_playlist_sync") + (page.syncing
                    ? " " + (page.syncing.current || 0) + (page.expected ? " / " + page.expected : "") : " · " + page.total)
                elide: Text.ElideRight
            }
            IconButton {
                icon: "refresh"
                tip: Api.t("refresh")
                disabled: !!page.running(page.syncKind)
                onClicked: Store.startJob(page.syncKind)
            }
        }
        Flow {
            id: tabs
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spacing.extraLarge
            Layout.rightMargin: Theme.spacing.extraLarge
            spacing: Theme.spacing.small
            Dropdown {
                id: picker
                visible: !page.liked && page.compact
                readonly property var choices: page.facets.concat([{ id: "genres", label: Api.t("genres") }],
                    Store.capabilities.scanFolders ? [{ id: "folders", label: Api.t("folders") }] : [])
                text: page.tabLabel(choices.find(item => item.id === page.tab) || page.facets[0])
                onClicked: Nav.menu(choices.map(item => ({
                    label: page.tabLabel(item), checked: item.id === page.tab,
                    action: () => Nav.libraryView(item.id, ["folders", "genres"].includes(item.id) ? {} : filters.forTab(item.id))
                })), picker, 0, height)
            }
            Row {
                visible: Theme.material && !page.liked && !page.compact
                spacing: 2
                Repeater {
                    model: Theme.material && !page.liked && !page.compact ? page.facets : []
                    delegate: TextButton {
                        required property var modelData
                        required property int index
                        connected: true
                        first: index === 0
                        last: index === page.facets.length - 1
                        toggle: true
                        checked: page.tab === modelData.id
                        kind: "tonal"
                        icon: tabs.width > Theme.font.normal * 48 ? modelData.icon : ""
                        text: page.tabLabel(modelData)
                        onClicked: if (!checked) Nav.libraryView(modelData.id, filters.forTab(modelData.id))
                    }
                }
            }
            Repeater {
                model: !Theme.material && !page.liked && !page.compact ? page.facets : []
                delegate: Chip {
                    required property var modelData
                    text: page.tabLabel(modelData)
                    icon: tabs.width > Theme.font.normal * 48 ? modelData.icon : ""
                    selected: page.tab === modelData.id
                    onClicked: if (!selected) Nav.libraryView(modelData.id, filters.forTab(modelData.id))
                }
            }
            IconButton {
                id: browse
                visible: !page.liked && !page.compact
                icon: "more"
                kind: Theme.material ? "tonal" : "standard"
                toggle: true
                checked: page.tab === "genres" || page.tab === "folders"
                tip: Api.t("library")
                onClicked: Nav.menu([
                    { label: Api.t("genres"), checked: page.tab === "genres", action: () => Nav.libraryView("genres", {}) }
                ].concat(Store.capabilities.scanFolders ? [
                    { label: Api.t("folders"), checked: page.tab === "folders", action: () => Nav.libraryView("folders", {}) }
                ] : []), browse, 0, height)
            }
            IconButton {
                visible: page.compact && page.tab !== "folders"
                icon: "search"
                kind: Theme.material ? "tonal" : "standard"
                tip: Api.t("library_filter_placeholder")
                toggle: true
                checked: filters.narrowed
                onClicked: filterDialog.open()
            }
            IconButton {
                id: viewButton
                visible: !!page.sortKind
                icon: "tune"
                kind: Theme.material ? "tonal" : "standard"
                tip: Api.t("view")
                onClicked: Nav.menu(page.viewMenu(), viewButton, 0, height)
            }
            Dropdown {
                id: sortButton
                visible: page.sortKind !== ""
                text: {
                    if (!page.sortKind)
                        return ""
                    const option = page.sortOptions[page.sortKind].find(item => page.sameSort(item.value, Nav.librarySort[page.tab]))
                    if (page.sortKind === "songs" && page.songSort.local)
                        return table.labels[page.songSort.local] || Api.t("sort_field_year")
                    return option ? option.label : Api.t("sort_by")
                }
                onClicked: Nav.menu(page.sortMenu(), sortButton, 0, height)
            }
        }
        Item {
            id: filterHost
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spacing.extraLarge
            Layout.rightMargin: Theme.spacing.extraLarge
            visible: !page.compact && page.tab !== "folders"
            implicitHeight: filters.implicitHeight
            LibraryFilters {
                id: filters
                parent: page.compact ? compactFilters : filterHost
                width: parent.width
            }
        }
        Rectangle {
            visible: filters.tracks && !table.stacked
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spacing.large
            Layout.rightMargin: Theme.spacing.large
            Layout.preferredHeight: table.end
            Layout.bottomMargin: page.compact ? -Theme.unit : -Theme.spacing.normal
            color: page.scrollEdges?.before ? page.scrollEdges.headerTone : Theme.alpha(Theme.surface, 0)
            radius: Theme.rounding.normal
            Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
            TableHeader {
                table: page.layoutTable
                width: parent.width
                enabled: !page.view?.stale
            }
        }
        Loader {
            id: listing
            Layout.fillWidth: true
            Layout.fillHeight: true
            sourceComponent: ({ songs, favorites: songs, albums, artists, playlists, genres, folders })[page.tab] || songs
        }
    }

    App.Dialog {
        id: filterDialog
        objectName: "compactFilters"
        title: Api.t("library_filter_placeholder")
        onOpened: Nav.focusLibraryFilter()
        Item {
            id: compactFilters
            Layout.fillWidth: true
            implicitHeight: filters.implicitHeight
        }
        actions: TextButton { text: Api.t("close"); onClicked: filterDialog.close() }
    }
    Connections {
        target: Nav
        function onFocusLibraryFilter() {
            if (page.visible && page.compact && !filterDialog.visible && page.tab !== "folders")
                filterDialog.open()
        }
    }

    readonly property var empty: {
        const source = Store.activeSource
        if (filters.narrowed)
            return { title: page.liked && search ? Api.t("no_results_found", { query: search }) : Api.t("library_no_matches"),
                detail: Api.t("library_no_matches_detail"), label: Api.t("clear"), run: () => filters.clear() }
        if (Store.offlineReads)
            return { title: Api.t("library_empty_offline"), detail: Api.t("library_empty_offline_detail"),
                label: Api.t("offline_mode_turn_off"), run: () => Api.call("SetOffline", { offline: false }, reply => Store.network = reply) }
        if (source && source.anonymous && (liked || tab === "playlists"))
            return { title: Api.t(liked ? "source_anon_favorites" : "source_anon_playlists") }
        const settings = () => SettingsIndex.open("sources")
        if (source && (!source.authenticated || source.anonymous))
            return { title: Api.t("library_empty_signed_out"), detail: source.name, label: Api.t("library_sign_in"), run: settings }
        if (liked)
            return { title: Api.t("no_favorites"), detail: Api.t("heart_track_to_add") }
        if (tab === "playlists")
            return { title: Api.t("no_playlists_found"), label: Store.canEditPlaylists ? Api.t("add_playlist") : "", run: () => Nav.newPlaylist([]) }
        if (Store.capabilities.scanFolders && !Store.scanRoots.length)
            return { title: Api.t("library_empty_no_folder"), detail: Api.t("library_empty_no_folder_detail"), label: Api.t("library_add_folder"), run: settings }
        if (refreshKind)
            return { title: Api.t(Store.capabilities.scanFolders ? "no_tracks_in_library" : "library_empty_not_synced"),
                detail: Store.capabilities.scanFolders ? "" : Api.t("library_empty_not_synced_detail"),
                label: Api.t(Store.capabilities.scanFolders ? "rescan_library" : "refresh_music_library"), run: () => Store.startJob(page.refreshKind) }
        return { title: Api.t("no_tracks_found") }
    }

    Component {
        id: songs
        PagedList {
            id: trackList
            leftMargin: Theme.spacing.large
            rightMargin: Theme.spacing.large
            emptyIcon: "note"
            emptyTitle: page.empty.title
            emptyDetail: page.empty.detail || ""
            emptyActionLabel: page.empty.label || ""
            onEmptyAction: page.empty.run()
            call: "GetTracks"
            request: ({ filter: page.songFilter })
            items: reply => reply.items || []
            stamp: Store.generation("TABLE_TRACKS") + (page.songFilter.favorite ? Store.generation("TABLE_FAVORITES") : 0)
            folder: filters.filters.folder || ""
            table: page.layoutTable
            section.property: table.group ? "groupLabel" : ""
            section.labelPositioning: ViewSection.InlineLabels | ViewSection.CurrentLabelAtStart
            section.delegate: table.group ? groupHeading : null
            Component {
                id: groupHeading
                Rectangle {
                    // Required properties retain the first label when Qt recycles section delegates.
                    readonly property string heading: section
                    objectName: "groupLabel"
                    width: page.layoutTable.available
                    height: Theme.spacing.extraLarge + Theme.spacing.smaller
                    color: trackList.scrollEdges.headerTone
                    radius: Theme.rounding.normal
                    AppText {
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.left: parent.left
                        anchors.leftMargin: Theme.spacing.small
                        text: parent.heading
                        color: Theme.primaryText
                        font.weight: Font.DemiBold
                    }
                }
            }
            delegate: TrackRow {
                id: song
                required property var modelData
                required property int index
                width: ListView.view.width - 2 * Theme.spacing.large
                table: page.layoutTable
                markCurrent: page.whole || page.queued
                track: modelData
                position: index
                selection: trackList.selection
                onPlay: page.play(index, false)
                onMenu: (x, y) => Nav.menu(Nav.trackMenu(modelData), song, x, y)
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
            id: albumGrid
            facet: "albums"
            emptyIcon: "album"
            emptyTitle: page.empty.title
            emptyDetail: page.empty.detail || ""
            emptyActionLabel: page.empty.label || ""
            onEmptyAction: page.empty.run()
            call: "GetAlbums"
            lettersCall: filters.narrowed || ["ALBUM_ORDER_FIELD_ARTIST", "ALBUM_ORDER_FIELD_TITLE"].indexOf(page.albumSort.field) < 0 ? "" : "GetAlbumLetters"
            request: ({ query: page.albumQuery })
            items: reply => reply.albums || []
            stamp: Store.generation("TABLE_ALBUMS")
            delegate: Item {
                required property int index
                required property var modelData
                width: GridView.view.cellWidth
                height: GridView.view.cellHeight
                AlbumTile {
                    modelData: parent.modelData
                    listed: true
                    position: parent.index
                    selection: albumGrid.selection
                    playing: Store.playingAlbum(modelData.id)
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: parent.width - 18
                    asRow: albumGrid.asRow
                }
            }
        }
    }

    Component {
        id: artists
        PagedGrid {
            id: artistGrid
            facet: "artists"
            call: "GetArtists"
            emptyIcon: "person"
            emptyTitle: page.empty.title
            emptyDetail: page.empty.detail || ""
            emptyActionLabel: page.empty.label || ""
            onEmptyAction: page.empty.run()
            lettersCall: filters.narrowed || page.artistSort.field !== "ARTIST_ORDER_FIELD_NAME" ? "" : "GetArtistLetters"
            request: ({ query: page.artistQuery })
            items: reply => reply.artists || []
            stamp: Store.generation("TABLE_ARTISTS")
            onRowsChanged: {
                const missing = rows.filter(artist => !artist.artwork && !Store.askedArtwork[artist.key]).map(artist => artist.key)
                if (missing.length === 0)
                    return
                for (const key of missing)
                    Store.askedArtwork[key] = true
                Api.call("RefreshArtistArtwork", { keys: missing }, null, Api.diagnostic("RefreshArtistArtwork"))
            }
            delegate: Item {
                required property int index
                required property var modelData
                width: GridView.view.cellWidth
                height: GridView.view.cellHeight
                Tile {
                    id: artistTile
                    listed: true
                    position: parent.index
                    selection: artistGrid.selection
                    playing: Store.playingArtist(modelData.key)
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: parent.width - 18
                    asRow: artistGrid.asRow
                    title: modelData.name
                    subtitle: modelData.albumCount ? Api.t("album_count", {count:modelData.albumCount}) : Api.t("showcase_song_count", {count:modelData.trackCount})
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
        PlaylistGrid {
            search: page.search
            done: Store.playlistsLoaded
            failure: Store.playlistsError
            emptyTitle: page.empty.title
            emptyDetail: page.empty.detail || ""
            emptyActionLabel: page.empty.label || ""
            emptyIcon: "playlist"
            onEmptyAction: page.empty.run()
        }
    }
}
