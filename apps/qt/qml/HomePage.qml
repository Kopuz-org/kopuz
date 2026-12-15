import QtQuick
import QtQuick.Layouts

ScrollPage {
    id: page
    topPadding: Theme.material ? 0 : 28
    readonly property bool kopuz: !Theme.material
    readonly property int upcoming: Math.max(0, Store.queueLength - Store.queueIndex - 1)

    property var recents: []
    property var jumpBackIn: []
    property var added: []
    property var releases: []
    property var listen: []
    property var genreAlbums: []
    property var artists: []
    property var catalog: []
    property var daemonDial: null
    readonly property bool hasCatalog: UiPrefs.catalog
    onHasCatalogChanged: refresh.restart()
    property bool loaded: false
    property var mix: []
    property bool remixing: false
    property string topGenre: ""

    readonly property var lead: jumpBackIn.length > 0 ? jumpBackIn[0] : added.length > 0 ? added[0] : null
    readonly property var dialItems: {
        const out = []
        const seen = {}
        const add = (key, entry) => {
            if (!key || seen[key] || out.length >= 36)
                return
            seen[key] = true
            out.push(entry)
        }
        for (const pin of Store.pins || []) {
            let artwork = null
            if (pin.kind === "playlist") {
                const pl = (Store.playlists || []).find(item => item.id === pin.id)
                artwork = pl ? pl.artwork || null : null
            } else if (pin.kind === "album") {
                const al = jumpBackIn.find(item => item.id === pin.id) || added.find(item => item.id === pin.id)
                artwork = al ? al.artwork || null : null
            }
            add("p:" + pin.kind + ":" + pin.id, {
                kind: "pin",
                title: pin.title,
                artwork: artwork,
                icon: pin.kind === "artist" ? "person" : pin.kind === "playlist" ? "playlist" : "album",
                pinned: true,
                item: pin
            })
        }
        if (daemonDial !== null) {
            for (const entry of daemonDial) {
                if (entry.album) {
                    add("a:" + entry.album.id, {
                        kind: "album",
                        title: entry.album.title,
                        artwork: entry.album.artwork || null,
                        icon: "album",
                        pinned: false,
                        item: entry.album
                    })
                } else if (entry.track) {
                    add("t:" + entry.track.key, {
                        kind: "track",
                        title: entry.track.title,
                        artwork: entry.track.artwork || null,
                        icon: "note",
                        pinned: false,
                        item: entry.track
                    })
                } else if (entry.catalog) {
                    const c = entry.catalog
                    add("c:" + c.kind + ":" + c.id, {
                        kind: "catalog",
                        title: c.title,
                        artwork: c.artwork || null,
                        icon: c.kind === "CATALOG_ITEM_ARTIST" ? "person" : c.kind === "CATALOG_ITEM_PLAYLIST" ? "playlist" : "album",
                        pinned: false,
                        item: c
                    })
                }
            }
            return out
        }
        for (const album of jumpBackIn) {
            add("a:" + album.id, {
                kind: "album",
                title: album.title,
                artwork: album.artwork || null,
                icon: "album",
                pinned: false,
                item: album
            })
        }
        for (const track of recents) {
            if (track.albumId && seen["a:" + track.albumId])
                continue
            add("t:" + track.key, {
                kind: "track",
                title: track.title,
                artwork: track.artwork || null,
                icon: "note",
                pinned: false,
                item: track
            })
        }
        if (catalog.length > 0) {
            for (const entry of catalog[0].items || []) {
                add("c:" + entry.kind + ":" + entry.id, {
                    kind: "catalog",
                    title: entry.title,
                    artwork: entry.artwork || null,
                    icon: entry.kind === "CATALOG_ITEM_ARTIST" ? "person" : entry.kind === "CATALOG_ITEM_PLAYLIST" ? "playlist" : "album",
                    pinned: false,
                    item: entry
                })
            }
        }
        for (const album of added) {
            add("a:" + album.id, {
                kind: "album",
                title: album.title,
                artwork: album.artwork || null,
                icon: "album",
                pinned: false,
                item: album
            })
        }
        return out
    }
    Component.onCompleted: load()

    readonly property int generation: Store.generation("TABLE_RECENTS") + Store.generation("TABLE_ALBUMS")
    onGenerationChanged: refresh.restart()
    Timer {
        id: refresh
        interval: 800
        onTriggered: page.load()
    }

    function sample(albums) {
        const list = albums.slice()
        for (let i = 0; i < Math.min(list.length, 10); ++i) {
            const j = i + Math.floor(Math.random() * (list.length - i))
            const item = list[i]
            list[i] = list[j]
            list[j] = item
        }
        return list.slice(0, 10)
    }

    function load() {
        const hidden = UiPrefs.values.hiddenHome
        if (!hidden.includes("releases"))
            Api.call("GetAlbums", { query: { sort: [{ field: "ALBUM_ORDER_FIELD_YEAR", descending: true }] }, page: { limit: 20 } },
                reply => page.releases = (reply.albums || []).filter(album => album.year > 0), () => {})
        if (!hidden.includes("listen"))
            Api.call("GetAlbums", { page: { limit: 200 } }, reply => page.listen = page.sample(reply.albums || []), () => {})
        if (!hidden.includes("artists"))
            Api.call("GetListeningStats", {}, reply => page.artists = (reply.artists || []).slice(0, 18), () => {})
        if (hasCatalog && !hidden.includes("catalog"))
            Api.call("GetCatalog", {}, reply => page.catalog = reply.shelves || [], () => {})
        if (!hidden.includes("dial"))
            Api.call("GetQuickDial", { limit: 36 }, reply => page.daemonDial = reply.items || [], () => page.daemonDial = null)
        Api.call("GetRecentTracks", { limit: 60 }, reply => {
            const tracks = reply.items || []
            const order = []
            for (const track of tracks) {
                if (track.albumId && order.indexOf(track.albumId) < 0)
                    order.push(track.albumId)
            }
            page.recents = tracks
            const wanted = order.slice(0, 16)
            if (wanted.length === 0) {
                page.jumpBackIn = []
                page.loaded = true
                return
            }
            Api.call("GetAlbums", { query: { ids: { ids: wanted } }, page: { limit: wanted.length } }, albums => {
                const byId = {}
                for (const album of albums.albums || [])
                    byId[album.id] = album
                const fromTrack = id => {
                    const track = tracks.find(item => item.albumId === id)
                    return track && track.album ? { id: id, title: track.album, artist: track.artist, artwork: track.artwork } : null
                }
                page.jumpBackIn = wanted.map(id => byId[id] || fromTrack(id)).filter(album => !!album)
                page.loaded = true
            }, () => page.loaded = true)
        }, () => page.loaded = true)
        Api.call("GetForYou", {}, reply => page.mix = reply.mix ? reply.mix.items || [] : [], () => {})
        Api.call("GetTopGenre", {}, reply => {
            page.topGenre = reply.genre || ""
            if (page.topGenre && !hidden.includes("genre"))
                Api.call("GetAlbums", { query: { genre: page.topGenre }, page: { limit: 100 } },
                    albums => page.genreAlbums = page.sample(albums.albums || []), () => {})
        }, () => {})
        Api.call("GetRecentlyAddedAlbums", { limit: 20 }, reply => page.added = reply.albums || [], () => {})
    }

    function order(id) {
        return UiPrefs.home.findIndex(item => item.id === id)
    }

    GridLayout {
        Layout.fillWidth: true
        columns: 1
        rowSpacing: page.gap
        columnSpacing: 0
        ContinueCard {
            Layout.row: page.order("hero")
            Layout.column: 0
            visible: !UiPrefs.values.hiddenHome.includes("hero") && page.kopuz && !!Store.track
        }

        Banner {
            Layout.row: page.order("hero")
            Layout.column: 0
            visible: !UiPrefs.values.hiddenHome.includes("hero") && page.kopuz && !Store.track && !!page.lead
            album: page.lead
        }

        QuickDial {
            Layout.row: page.order("dial")
            Layout.column: 0
            visible: !UiPrefs.values.hiddenHome.includes("dial") && page.dialItems.length > 0
            items: page.dialItems
            showHistory: page.recents.length > 0
        }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spacing.extraLarge
            Layout.rightMargin: Theme.spacing.extraLarge
            Layout.row: page.order("jump")
            Layout.column: 0
            visible: !UiPrefs.values.hiddenHome.includes("jump") && page.kopuz && page.jumpBackIn.length > 0
            spacing: 14
            AppText {
                text: Api.t("listen_now")
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.title
                font.weight: Font.Bold
            }
            GridLayout {
                Layout.fillWidth: true
                columns: page.width > 1100 ? 3 : page.width > 700 ? 2 : 1
                columnSpacing: 16
                rowSpacing: 16
                Repeater {
                    model: page.kopuz ? page.jumpBackIn.slice(0, page.width > 1100 ? 9 : 6) : []
                    delegate: ListenCard {}
                }
            }
        }

        Item {
            Layout.fillWidth: true
            Layout.preferredHeight: 64
            Layout.row: page.order("hero")
            Layout.column: 0
            visible: !UiPrefs.values.hiddenHome.includes("hero") && !page.lead && !page.kopuz
            AppText {
                anchors.left: parent.left
                anchors.leftMargin: Theme.spacing.extraLarge
                anchors.bottom: parent.bottom
                text: Api.t("home")
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.display
                font.weight: Font.Bold
            }
        }

        Hero {
            Layout.row: page.order("hero")
            Layout.column: 0
            visible: !UiPrefs.values.hiddenHome.includes("hero") && !!page.lead && !page.kopuz
            artwork: page.lead ? page.lead.artwork || null : null
            kicker: page.jumpBackIn.length > 0 ? Api.t("jump_back_in") : qsTr("Recently added")
            title: page.lead ? page.lead.title : ""
            subtitle: page.lead ? page.lead.artist : ""
            detail: page.lead && page.lead.year ? String(page.lead.year) : ""
            implicitHeight: 360

            TextButton {
                text: Api.t("play")
                icon: "play"
                onClicked: Store.play({ album: { id: page.lead.id } })
            }
            TextButton {
                text: Api.t("shuffle")
                icon: "shuffle"
                kind: "tonal"
                onClicked: Store.play({ album: { id: page.lead.id } }, null, true)
            }
            TextButton {
                text: Api.t("palette_hint_open")
                kind: "outlined"
                onClicked: Nav.openAlbum(page.lead.id, page.lead.title)
            }
        }

        Shelf {
            Layout.fillWidth: true
            Layout.row: page.order("jump")
            Layout.column: 0
            visible: !UiPrefs.values.hiddenHome.includes("jump") && page.jumpBackIn.length > 1 && !page.kopuz
            title: Api.t("jump_back_in")
            model: page.jumpBackIn.slice(1)
            delegate: AlbumTile {}
        }

        ColumnLayout {
            id: forYou
            Layout.fillWidth: true
            Layout.row: page.order("mix")
            Layout.column: 0
            visible: !UiPrefs.values.hiddenHome.includes("mix") && page.mix.length > 0
            spacing: 8

            RowLayout {
                Layout.fillWidth: true
                Layout.leftMargin: Theme.spacing.extraLarge
                Layout.rightMargin: Theme.spacing.extraLarge
                spacing: 8
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 0
                    AppText {
                        text: Api.t("for_you")
                        color: Theme.m3onSurface
                        font.pixelSize: Theme.font.title
                        font.weight: Font.Bold
                    }
                    AppText {
                        visible: page.topGenre.length > 0
                        text: qsTr("From what you like, with a lean towards %1").arg(page.topGenre)
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.normal
                    }
                }
                TextButton {
                    text: Api.t("play")
                    icon: "play"
                    onClicked: Store.playTracks(page.mix, 0)
                }
                IconButton {
                    icon: "refresh"
                    tip: qsTr("Make a new mix")
                    disabled: page.remixing
                    onClicked: {
                        page.remixing = true
                        Api.call("RefreshForYou", {}, reply => {
                            page.remixing = false
                            page.mix = reply.mix ? reply.mix.items || [] : []
                        }, () => page.remixing = false)
                    }
                }
                TextButton {
                    visible: page.topGenre.length > 0
                    kind: "tonal"
                    icon: "category"
                    text: page.topGenre
                    onClicked: Nav.open("GenrePage", { genre: page.topGenre })
                }
            }

            Shelf {
                Layout.fillWidth: true
                model: page.mix
                tileWidth: 152
                delegate: Tile {
                    id: mixTile
                    required property var modelData
                    required property int index
                    implicitWidth: 152
                    title: modelData.title
                    subtitle: modelData.artist || ""
                    artwork: modelData.artwork || null
                    icon: "note"
                    onOpen: Store.playTracks(page.mix, index)
                    onPlay: Store.playTracks(page.mix, index)
                    onMenu: (x, y) => Nav.menu(Nav.trackMenu(modelData, () => Store.playTracks(page.mix, index)), mixTile, x, y)
                }
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.row: page.order("recent")
            Layout.column: 0
            visible: !UiPrefs.values.hiddenHome.includes("recent") && page.recents.length > 0
            spacing: 8
            AppText {
                Layout.leftMargin: Theme.spacing.extraLarge
                text: Api.t("recently_played")
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.title
                font.weight: Font.Bold
            }
            GridLayout {
                Layout.fillWidth: true
                Layout.leftMargin: Theme.spacing.large
                Layout.rightMargin: Theme.spacing.large
                columns: page.width > 1000 ? 2 : 1
                columnSpacing: 12
                rowSpacing: 0
                Repeater {
                    model: page.recents.slice(0, page.width > 1000 ? 12 : 8)
                    delegate: TrackRow {
                        id: recent
                        required property var modelData
                        required property int index
                        Layout.fillWidth: true
                        track: modelData
                        position: index
                        first: index < (page.width > 1000 ? 2 : 1)
                        last: index + (page.width > 1000 ? 2 : 1) >= Math.min(page.recents.length, page.width > 1000 ? 12 : 8)
                        showsAlbum: false
                        onPlay: Store.playTracks(page.recents, index)
                        onMenu: (x, y) => Nav.menu(Nav.trackMenu(modelData), recent, x, y)
                    }
                }
            }
        }

        Shelf {
            Layout.fillWidth: true
            Layout.row: page.order("listen")
            Layout.column: 0
            title: Api.t("listen_now")
            visible: !UiPrefs.values.hiddenHome.includes("listen") && page.listen.length > 0
            model: page.listen
            delegate: AlbumTile {}
        }
        Shelf {
            Layout.fillWidth: true
            Layout.row: page.order("genre")
            Layout.column: 0
            title: Api.t("made_for_you")
            strapline: page.topGenre
            visible: !UiPrefs.values.hiddenHome.includes("genre") && page.genreAlbums.length > 0
            model: page.genreAlbums
            delegate: AlbumTile {}
        }
        Shelf {
            Layout.fillWidth: true
            Layout.row: page.order("releases")
            Layout.column: 0
            title: Api.t("new_releases")
            visible: !UiPrefs.values.hiddenHome.includes("releases") && page.releases.length > 0
            model: page.releases
            delegate: AlbumTile {}
        }
        Shelf {
            Layout.fillWidth: true
            Layout.row: page.order("artists")
            Layout.column: 0
            title: Api.t("top_artists")
            visible: !UiPrefs.values.hiddenHome.includes("artists") && page.artists.length > 0
            model: page.artists
            delegate: Tile {
                required property var modelData
                title: modelData.name
                subtitle: Api.plural(qsTr("%1 play"), qsTr("%1 plays"), modelData.plays)
                round: true
                icon: "person"
                onOpen: {
                    Nav.query = modelData.name
                    Nav.go("search")
                }
            }
        }
        Shelf {
            Layout.fillWidth: true
            Layout.row: page.order("lists")
            Layout.column: 0
            title: Api.t("home_section_playlists")
            visible: !UiPrefs.values.hiddenHome.includes("lists") && Store.playlists.length > 0
            model: Store.playlists
            delegate: Tile {
                id: playlist
                required property var modelData
                title: modelData.name
                artwork: modelData.artwork || null
                icon: "playlist"
                onOpen: Nav.open("PlaylistPage", { playlistId: modelData.id, title: modelData.name })
                onPlay: Store.play({ playlist: { id: modelData.id } })
                onMenu: (x, y) => Nav.menu(Nav.playlistMenu(modelData), playlist, x, y)
            }
        }
        CatalogShelves {
            Layout.row: page.order("catalog")
            Layout.column: 0
            visible: page.hasCatalog && !UiPrefs.values.hiddenHome.includes("catalog") && page.catalog.length > 0
            model: page.catalog
        }
        Shelf {
            Layout.fillWidth: true
            Layout.row: page.order("added")
            Layout.column: 0
            visible: !UiPrefs.values.hiddenHome.includes("added") && page.added.length > 0
            title: page.kopuz ? Api.t("recently_added") : qsTr("Recently added")
            model: page.added
            delegate: AlbumTile {}
        }
    }

    Loading {
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: 120
        visible: !page.loaded && !page.lead
    }

    AppText {
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: 120
        visible: page.loaded && !page.lead && page.recents.length === 0
        text: qsTr("Nothing played yet. Your library is waiting.")
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.large
    }

    TextButton {
        id: customize
        Layout.alignment: Qt.AlignHCenter
        Layout.bottomMargin: 8
        visible: page.loaded
        kind: "text"
        icon: "tune"
        text: Api.t("customize_home")
        onClicked: {
            const hidden = UiPrefs.values.hiddenHome
            const entries = UiPrefs.home.map(item => ({
                label: item.label, checked: !hidden.includes(item.id),
                action: () => UiPrefs.show("hiddenHome", item.id, hidden.includes(item.id))
            }))
            if (hidden.length)
                entries.push({ divider: true }, { label: qsTr("Show Everything"), icon: "refresh", action: () => UiPrefs.set("hiddenHome", []) })
            Nav.menu(entries, customize, 0, -8)
        }
    }

    component ContinueCard: Rectangle {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        implicitHeight: 178
        radius: Theme.rounding.large
        color: Theme.surfaceContainerLow
        border.width: 1
        border.color: Theme.outlineVariant

        MouseArea {
            anchors.fill: parent
            cursorShape: Qt.PointingHandCursor
            onClicked: Nav.nowPlaying = true
        }

        RowLayout {
            anchors.fill: parent
            anchors.margins: 22
            spacing: 22
            Cover {
                Layout.preferredWidth: 132
                Layout.preferredHeight: 132
                artwork: Store.track ? Store.track.artwork || null : null
                radius: Theme.rounding.normal
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 4
                AppText {
                    text: Api.t("continue")
                    color: Theme.primary
                    font.pixelSize: Theme.font.smaller
                    font.weight: Font.Bold
                }
                AppText {
                    Layout.fillWidth: true
                    text: Store.track ? Store.track.title : ""
                    color: Theme.m3onSurface
                    font.pixelSize: Theme.font.headline - 4
                    font.weight: Font.Bold
                    elide: Text.ElideRight
                }
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8
                    AppText {
                        Layout.fillWidth: true
                        text: Store.track ? Store.track.artist : ""
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.normal
                        elide: Text.ElideRight
                    }
                    AppText {
                        visible: page.upcoming > 0
                        text: qsTr("%1 left").arg(page.upcoming)
                        color: Theme.alpha(Theme.m3onSurfaceVariant, 0.6)
                        font.pixelSize: Theme.font.normal
                    }
                }
            }
            TextButton {
                kind: "tonal"
                height_: 44
                icon: Store.playing ? "pause" : "play"
                text: Store.playing ? Api.t("pause") : Api.t("play")
                onClicked: Store.toggle()
            }
        }
    }

    component Banner: Item {
        id: banner
        property var album: null
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        implicitHeight: 340

        Cover {
            anchors.fill: parent
            artwork: banner.album ? banner.album.artwork || null : null
            hq: true
            radius: Theme.rounding.large
        }
        Rectangle {
            anchors.fill: parent
            radius: Theme.rounding.large
            gradient: Gradient {
                orientation: Gradient.Horizontal
                GradientStop { position: 0; color: Qt.rgba(0, 0, 0, 0.95) }
                GradientStop { position: 0.5; color: Qt.rgba(0, 0, 0, 0.95) }
                GradientStop { position: 1; color: Qt.rgba(0, 0, 0, 0.2) }
            }
        }
        Rectangle {
            anchors.fill: parent
            color: "transparent"
            radius: Theme.rounding.large
            border.width: 1
            border.color: Theme.outlineVariant
        }
        ColumnLayout {
            anchors.left: parent.left
            anchors.leftMargin: 48
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width * 0.6
            spacing: 0
            AppText {
                Layout.fillWidth: true
                Layout.bottomMargin: 14
                text: banner.album ? banner.album.title : ""
                color: "#ffffff"
                font.pixelSize: page.width > 900 ? 48 : 30
                font.weight: Font.DemiBold
                maximumLineCount: 2
                wrapMode: Text.Wrap
                elide: Text.ElideRight
            }
            AppText {
                Layout.fillWidth: true
                Layout.bottomMargin: 28
                visible: !!banner.album && !!banner.album.artist
                text: banner.album ? qsTr("by %1").arg(banner.album.artist) : ""
                color: Qt.rgba(1, 1, 1, 0.85)
                font.pixelSize: Theme.font.large
                font.weight: Font.Medium
                elide: Text.ElideRight
            }
            RowLayout {
                spacing: 14
                TextButton {
                    height_: 44
                    icon: "play"
                    text: Api.t("start_listening")
                    onClicked: Store.play({ album: { id: banner.album.id } })
                }
                IconButton {
                    icon: "open_new"
                    size: 44
                    iconColor: "#ffffff"
                    tip: Api.t("palette_hint_open")
                    onClicked: Nav.openAlbum(banner.album.id, banner.album.title)
                }
            }
        }
    }

    component ListenCard: Rectangle {
        id: card
        required property var modelData
        Layout.fillWidth: true
        Layout.preferredWidth: 1
        implicitHeight: 72
        radius: Theme.rounding.large
        color: area.containsMouse ? Theme.surfaceContainerHigh : Theme.surfaceContainerLow
        border.width: 1
        border.color: Theme.outlineVariant

        MouseArea {
            id: area
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onClicked: mouse => {
                if (mouse.button === Qt.RightButton)
                    Nav.menu(Nav.albumMenu(card.modelData), card, mouse.x, mouse.y)
                else
                    Nav.openAlbum(card.modelData.id, card.modelData.title)
            }
            onDoubleClicked: Store.play({ album: { id: card.modelData.id } })
        }
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 12
            anchors.rightMargin: 8
            spacing: 12
            Cover {
                Layout.preferredWidth: 48
                Layout.preferredHeight: 48
                artwork: card.modelData.artwork || null
                radius: Theme.rounding.small
                Rectangle {
                    anchors.fill: parent
                    radius: parent.radius
                    visible: area.containsMouse || playArea.containsMouse
                    color: Qt.rgba(0, 0, 0, 0.45)
                    Icon {
                        anchors.centerIn: parent
                        name: "play"
                        size: 22
                        color: "#ffffff"
                    }
                }
                MouseArea {
                    id: playArea
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: Store.play({ album: { id: card.modelData.id } })
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2
                AppText {
                    Layout.fillWidth: true
                    text: card.modelData.title
                    color: Theme.m3onSurface
                    font.pixelSize: Theme.font.larger
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                }
                AppText {
                    Layout.fillWidth: true
                    text: card.modelData.artist || ""
                    color: Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.normal
                    elide: Text.ElideRight
                }
            }
            IconButton {
                id: dots
                icon: "more_horiz"
                size: 30
                tip: qsTr("More")
                onClicked: Nav.menu(Nav.albumMenu(card.modelData), dots, 0, dots.height + 4)
            }
        }
    }
}
