import QtQuick
import QtQuick.Layouts

ScrollPage {
    id: page
    topPadding: 0
    property string artistKey
    property string name
    property var info: null
    property var about: null
    property var similar: []
    property bool bioOpen: false
    readonly property var others: UiPrefs.values.similarArtists && similar.length ? similar : about?.similar || []
    readonly property bool hasAbout: !!(about?.biography || about?.link || others.length)
    readonly property var prefs: UiPrefs.values.facets.artist || ({})
    property bool showAbout: false
    readonly property string section: showAbout && hasAbout ? "about" : prefs.section || "tracks"
    readonly property bool asRow: (prefs.view || UiPrefs.values.view) === "table"
    readonly property var criteria: prefs.orderBy || [{ field: "ALBUM_ORDER_FIELD_YEAR", descending: true }]
    readonly property var fields: ["title", "year", "genre"].filter(field => albums.some(row => !!row[field]))
    property var raw: []
    readonly property var tracks: listing.sortedRows(Store.offlineReads ? raw.filter(row => row.cached || row.offline) : raw)
    readonly property real totalMs: tracks.reduce((sum, row) => sum + Number(row.durationMs || 0), 0)
    property var albums: []
    property bool missing: false
    property string failure: ""
    property bool loading: true
    property bool readingTracks: true
    property bool readingAlbums: true
    property string trackFailure: ""
    property string albumFailure: ""
    property int serial: 0
    property int albumSerial: 0
    readonly property bool broken: !!failure || (missing && !readingTracks && !readingAlbums && !raw.length && !albums.length && !trackFailure && !albumFailure)
    readonly property bool albumView: section === "albums"
    readonly property bool empty: albumView ? !albums.length : !tracks.length
    readonly property bool reading: albumView ? readingAlbums : readingTracks
    readonly property string issue: albumView ? albumFailure : trackFailure
    readonly property bool offline: !albumView && Store.offlineReads
    function choose(value) {
        showAbout = value === "about"
        if (!showAbout)
            UiPrefs.setFacet("artist", { section: value })
        contentY = 0
    }

    function criterion(field, descending) {
        const next = criteria.filter(item => item.field !== field)
        if (descending !== undefined) {
            const index = criteria.findIndex(item => item.field === field)
            next.splice(index < 0 ? next.length : index, 0, { field, descending })
        }
        UiPrefs.setFacet("artist", { orderBy: next })
        readAlbums()
    }

    function sortMenu() {
        const active = criteria.map(item => item.field.slice("ALBUM_ORDER_FIELD_".length).toLowerCase())
        const options = active.concat(fields.filter(key => !active.includes(key)))
        return options.filter(key => fields.includes(key)).map(key => {
            const field = "ALBUM_ORDER_FIELD_" + key.toUpperCase()
            const index = active.indexOf(key)
            const item = criteria[index]
            return {
                label: (item ? (index + 1) + ". " : "") + Api.t("sort_field_" + key),
                submenu: true,
                action: () => Nav.submenu([
                    { label: Api.t("sort_ascending"), checked: !!item && !item.descending, action: () => page.criterion(field, false) },
                    { label: Api.t("sort_descending"), checked: !!item?.descending, action: () => page.criterion(field, true) },
                    { label: Api.t("sort_remove"), disabled: !item, action: () => page.criterion(field) }
                ])
            }
        })
    }

    onBrokenChanged: follow()
    onVisibleChanged: follow()
    // Nav.replace swaps whichever page is on screen, so a late answer waits for this one.
    function follow() {
        if (visible && broken && failure === "" && Store.capabilities.discover)
            Nav.replace("CatalogPage", { kind: "CATALOG_ITEM_ARTIST", itemId: artistKey, title: info ? info.name : name })
    }

    readonly property int stamp: Store.generation("TABLE_ARTISTS") + Store.generation("TABLE_ALBUMS") + Store.generation("TABLE_TRACKS")
    readonly property bool wantSimilar: UiPrefs.values.similarArtists
    onStampChanged: load()
    onWantSimilarChanged: {
        if (wantSimilar && !similar.length)
            readSimilar(info?.name || name)
    }
    Component.onCompleted: load()

    function readSimilar(artist, mine = serial) {
        if (!UiPrefs.values.similarArtists || !artist)
            return
        Api.call("GetSimilarArtists", { name: artist }, reply => {
            if (page && mine === page.serial)
                page.similar = reply.artists || []
        }, Api.diagnostic("GetSimilarArtists"))
    }

    function load() {
        serial += 1
        const mine = serial
        missing = false
        failure = ""
        loading = true
        readingTracks = true
        readingAlbums = true
        if (name)
            readSimilar(name, mine)
        Api.call("GetArtist", { key: artistKey }, reply => {
            if (!page || mine !== page.serial)
                return
            page.info = reply.info || null
            page.missing = !page.info
            if (!page.name && page.info?.name)
                readSimilar(page.info.name, mine)
            page.loading = false
        }, error => {
            if (!page || mine !== page.serial)
                return
            if (error.code === 5)
                page.missing = true
            else
                page.failure = error.message || Api.t("qt_error")
            page.loading = false
        })
        about = null
        similar = []
        if (Store.capabilities.artistInfo)
            Api.call("GetArtistInfo", { key: artistKey }, reply => {
                if (page && mine === page.serial)
                    page.about = reply.about || null
            }, Api.diagnostic("GetArtistInfo"))
        trackFailure = ""
        Api.all("GetArtistTracks", { key: artistKey }, reply => reply.items || [], rows => {
            if (page && mine === page.serial) {
                page.raw = rows
                page.readingTracks = false
            }
        }, error => {
            if (page && mine === page.serial) {
                page.trackFailure = error.message || Api.t("library_read_failed")
                page.readingTracks = false
            }
        })
        readAlbums()
    }

    function readAlbums() {
        const mine = ++albumSerial
        albumFailure = ""
        readingAlbums = true
        Api.all("GetAlbums", { query: { artistKey, sort: criteria } },
            reply => reply.albums || [], items => {
                if (page && mine === page.albumSerial) {
                    page.albums = items
                    page.readingAlbums = false
                }
            }, error => {
                if (page && mine === page.albumSerial) {
                    page.albumFailure = error.message || Api.t("library_read_failed")
                    page.readingAlbums = false
                }
            })
    }

    TrackTable {
        id: listing
        objectName: "artistTable"
        fixed: true
        facet: "artist"
        available: column.width
        selection: column.selection
        sort: ({})
        initial: page.raw.some(row => !!row.artist) ? ["title", "artist", "album", "durationMs"] : ["title", "album", "durationMs"]
        onSorted: (field, down) => listing.sort = { local: field, reverse: down }
    }
    LoadingHero { visible: page.loading; round: true }

    EmptyState {
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: 120
        visible: page.broken && (page.failure !== "" || !Store.capabilities.discover)
        error: page.failure !== ""
        icon: "person"
        title: page.failure !== "" ? Api.t("qt_artist_load") : Api.t("artist_not_found")
        detail: page.failure !== "" ? page.failure : Api.t("qt_missing")
        actionLabel: page.failure !== "" ? Api.t("update_retry") : Api.t("go_back")
        onAction: page.failure !== "" ? page.load() : Nav.back()
    }

    readonly property string barTitle: hero.title
    Hero {
        id: hero
        viewportHeight: page.height - page.controls
        visible: !page.broken && !page.loading
        artwork: page.info ? page.info.artwork || null : null
        round: true
        icon: "person"
        kicker: Api.t("artist")
        coverTip: Api.t("change_photo")
        pickCover: Store.capabilities.editTags ? () => Nav.pickArtwork({ artistKey: page.artistKey }) : null
        coverMenu: () => Nav.artistMenu({ key: page.artistKey, name: page.info ? page.info.name : page.name })
        title: page.info ? page.info.name : page.name
        detail: Api.joined([page.info ? Api.t("album_count", { count: page.info.albumCount || 0 }) : "",
            page.readingTracks ? "" : Api.t("showcase_song_count", { count: page.tracks.length }),
            page.totalMs ? Api.clock(page.totalMs) : ""])

        Row {
            spacing: Theme.material ? 2 : 10
            TextButton {
                text: Api.t("play")
                icon: "play"
                kind: "filled"
                connected: Theme.material
                first: true
                disabled: !page.tracks.length
                onClicked: Store.playTracks(page.tracks, 0, false)
            }
            TextButton {
                text: Api.t("shuffle")
                icon: "shuffle"
                kind: "tonal"
                connected: Theme.material
                last: true
                disabled: !page.tracks.length
                onClicked: Store.playTracks(page.tracks, null, true)
            }
        }
        TextButton {
            visible: !!Store.capabilities.artistRadio
            text: Api.t("radio_station_col")
            icon: "radio"
            kind: Theme.material ? "tonal" : "outlined"
            onClicked: Store.play({ artistRadio: { key: page.artistKey } })
        }
        DownloadToggle { tracks: page.tracks }
        IconButton {
            id: more
            icon: "more"
            kind: Theme.material ? "tonal" : "standard"
            tip: Api.t("more_options")
            onClicked: Nav.menu(Nav.headerMenu(Nav.artistMenu({ key: page.artistKey, name: page.info ? page.info.name : page.name })), more, 0, more.height + 4)
        }
    }

    Flow {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.large
        Layout.rightMargin: Theme.spacing.large
        visible: !page.broken
        spacing: Theme.spacing.small
        Segmented {
            objectName: "artistSwitch"
            options: [{ label: Api.t("tracks"), value: "tracks" }, { label: Api.t("albums"), value: "albums" }]
                .concat(page.hasAbout ? [{ label: Api.t("artist_about"), value: "about" }] : [])
            value: page.section
            onChosen: value => page.choose(value)
        }
        Row {
            visible: page.albumView
            spacing: Theme.material ? 2 : Theme.spacing.small
            TextButton {
                kind: Theme.material ? "tonal" : "outlined"
                connected: Theme.material && page.fields.length > 0
                first: true
                text: Api.t(page.asRow ? "view_grid" : "view_list")
                onClicked: UiPrefs.setFacet("artist", { view: page.asRow ? "grid" : "table" })
            }
            TextButton {
                id: sort
                visible: page.fields.length > 0
                kind: Theme.material ? "tonal" : "outlined"
                connected: Theme.material
                last: true
                text: Api.t("sort_by")
                onClicked: Nav.menu(page.sortMenu(), sort, 0, height)
            }
        }
    }

    LoadingBands {
        visible: !page.broken && page.section !== "about" && page.empty && page.reading
        tiles: page.albumView && !page.asRow
    }
    EmptyState {
        Layout.alignment: Qt.AlignHCenter
        visible: !page.broken && page.section !== "about" && page.empty && !page.reading
        error: !!page.issue
        icon: page.albumView ? "album" : "note"
        title: Api.t(error ? "library_read_failed" : page.albumView ? "no_albums_found" : page.offline ? "library_empty_offline" : "no_tracks_found")
        detail: page.issue || (page.offline ? Api.t("library_empty_offline_detail") : "")
        actionLabel: error ? Api.t("retry") : page.offline ? Api.t("offline_mode_turn_off") : ""
        onAction: {
            if (error)
                page.albumView ? page.readAlbums() : page.load()
            else
                Api.call("SetOffline", { offline: false }, reply => Store.network = reply)
        }
    }

    TableHeader {
        Layout.leftMargin: Theme.spacing.large
        Layout.bottomMargin: -page.gap
        visible: column.visible && !listing.stacked
        table: listing
    }
    TrackColumn {
        id: column
        visible: page.section === "tracks" && !page.broken && page.tracks.length > 0
        table: listing
        primaryList: true
        canDelete: !!Store.capabilities.deleteFromDisk
        tracks: visible ? page.tracks : []
    }
    ArtistAlbums {
        visible: page.albumView && !page.broken && !!page.albums.length
        albums: page.albums
        asRow: page.asRow
    }

    Rectangle {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: page.section === "about" && !!(page.about?.biography || page.about?.link)
        implicitHeight: bioContent.implicitHeight + (Theme.material ? Theme.spacing.extraLarge * 2 : 0)
        radius: Theme.material ? Theme.corner(24) : 0
        color: Theme.material ? Theme.surfaceContainer : "transparent"
        ColumnLayout {
            id: bioContent
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            anchors.leftMargin: Theme.material ? Theme.spacing.extraLarge : 0
            anchors.rightMargin: Theme.material ? Theme.spacing.extraLarge : 0
            spacing: 10
            AppText {
                text: Api.t("artist_about")
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.title
                font.weight: Theme.material ? Font.ExtraBold : Font.Bold
            }
            AppText {
                Layout.fillWidth: true
                Layout.maximumWidth: 760
                text: page.about ? page.about.biography || "" : ""
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.larger
                lineHeight: 1.25
                wrapMode: Text.Wrap
                maximumLineCount: page.bioOpen ? 1000 : 4
                elide: Text.ElideRight
            }
            RowLayout {
                spacing: Theme.material ? 8 : 4
                TextButton {
                    kind: Theme.material ? "tonal" : "text"
                    visible: !!page.about?.biography
                    text: Api.t(page.bioOpen ? "discover_show_less" : "discover_show_more")
                    onClicked: page.bioOpen = !page.bioOpen
                }
                TextButton {
                    visible: !!page.about && !!page.about.link
                    kind: "text"
                    icon: "open_new"
                    text: Api.t("artist_info_link")
                    onClicked: Qt.openUrlExternally(page.about.link)
                }
            }
        }
    }

    Rectangle {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: page.section === "about" && page.others.length > 0
        implicitHeight: similarContent.implicitHeight + (Theme.material ? Theme.spacing.extraLarge * 2 : 0)
        radius: Theme.material ? Theme.corner(24) : 0
        color: Theme.material ? Theme.surfaceContainer : "transparent"
        ColumnLayout {
            id: similarContent
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            anchors.leftMargin: Theme.material ? Theme.spacing.extraLarge : 0
            anchors.rightMargin: Theme.material ? Theme.spacing.extraLarge : 0
            spacing: 12
            AppText {
                text: Api.t("similar_artists")
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.title
                font.weight: Theme.material ? Font.ExtraBold : Font.Bold
            }
            Flow {
                Layout.fillWidth: true
                spacing: 8
                Repeater {
                    model: page.others
                    delegate: Chip {
                        required property var modelData
                        text: modelData.name
                        onClicked: {
                            if (modelData.key)
                                Nav.openArtist(modelData.key, modelData.name)
                            else {
                                Nav.query = modelData.name
                                Nav.go("search")
                            }
                        }
                    }
                }
            }
        }
    }

    PluginPanels {
        place: "PANEL_PLACE_ARTIST"
        target: page.artistKey ? { artistKey: page.artistKey } : ({})
    }
}
