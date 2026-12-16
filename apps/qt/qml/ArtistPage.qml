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
    readonly property var others: similar.length > 0 ? similar : (about ? about.similar || [] : [])
    property var tracks: []
    property var albums: []
    property bool expanded: false
    property int trackTotal: 0
    property bool missing: false
    property string failure: ""
    property int pending: 0
    property int serial: 0
    readonly property bool broken: failure !== "" || (missing && pending === 0 && tracks.length === 0 && albums.length === 0)
    onBrokenChanged: {
        if (broken && failure === "" && Store.capabilities.discover)
            Nav.replace("CatalogPage", { kind: "CATALOG_ITEM_ARTIST", itemId: artistKey, title: info ? info.name : name })
    }

    readonly property int stamp: Store.generation("TABLE_ARTISTS") + Store.generation("TABLE_ALBUMS")
    onStampChanged: load()
    Component.onCompleted: load()

    function load() {
        serial += 1
        const mine = serial
        missing = false
        failure = ""
        pending = 3
        let askedSimilar = false
        if (name) {
            askedSimilar = true
            Api.call("GetSimilarArtists", { name: name }, reply => {
                if (mine === page.serial)
                    page.similar = reply.artists || []
            }, () => {})
        }
        Api.call("GetArtist", { key: artistKey }, reply => {
            if (mine !== page.serial)
                return
            page.info = reply.info || null
            page.missing = !page.info
            if (!askedSimilar && page.info && page.info.name) {
                askedSimilar = true
                Api.call("GetSimilarArtists", { name: page.info.name }, sim => {
                    if (mine === page.serial)
                        page.similar = sim.artists || []
                }, () => {})
            }
            page.pending -= 1
        }, error => {
            if (mine !== page.serial)
                return
            if (error.code === 5)
                page.missing = true
            else
                page.failure = error.message || qsTr("Something went wrong")
            page.pending -= 1
        })
        about = null
        similar = []
        if (Store.capabilities.artistInfo)
            Api.call("GetArtistInfo", { key: artistKey }, reply => {
                if (mine === page.serial)
                    page.about = reply.about || null
            }, () => {})
        Api.call("GetArtistTracks", { key: artistKey, page: { limit: 50 } }, reply => {
            if (mine !== page.serial)
                return
            page.tracks = reply.items || []
            page.trackTotal = Math.max(reply.total || 0, page.tracks.length)
            page.pending -= 1
        }, () => {
            if (mine === page.serial)
                page.pending -= 1
        })
        Api.all("GetAlbums", { query: { artistKey: artistKey, sort: [{ field: "ALBUM_ORDER_FIELD_YEAR", descending: true }] } },
            reply => ({ items: reply.albums || [], total: reply.total || 0 }), items => {
                if (mine !== page.serial)
                    return
                page.albums = items
                page.pending -= 1
            }, () => {
                if (mine === page.serial)
                    page.pending -= 1
            })
    }

    EmptyState {
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: 120
        visible: page.broken && (page.failure !== "" || !Store.capabilities.discover)
        error: page.failure !== ""
        icon: "person"
        title: page.failure !== "" ? qsTr("Couldn't load this artist") : Api.t("artist_not_found")
        detail: page.failure !== "" ? page.failure : qsTr("They may have been removed from the library or the source.")
        actionLabel: page.failure !== "" ? qsTr("Try Again") : qsTr("Go Back")
        onAction: page.failure !== "" ? page.load() : Nav.back()
    }

    Hero {
        visible: !page.broken
        artwork: page.info ? page.info.artwork || null : null
        round: true
        icon: "person"
        kicker: Api.t("artist")
        coverTip: Api.t("change_photo")
        pickCover: Store.capabilities.editTags ? () => Nav.pickArtwork({ artistKey: page.artistKey }) : null
        coverMenu: () => Nav.artistMenu({ key: page.artistKey, name: page.info ? page.info.name : page.name })
        title: page.info ? page.info.name : page.name
        detail: page.info ? [page.info.albumCount ? Api.plural(qsTr("%1 album"), qsTr("%1 albums"), page.info.albumCount) : "",
            page.info.trackCount ? Api.plural(qsTr("%1 song"), qsTr("%1 songs"), page.info.trackCount) : ""].filter(part => !!part).join("  ·  ") : ""

        TextButton {
            text: Api.t("play")
            icon: "play"
            onClicked: Store.play({ artistKey: page.artistKey })
        }
        TextButton {
            text: Api.t("shuffle")
            icon: "shuffle"
            kind: "tonal"
            onClicked: Store.play({ artistKey: page.artistKey }, null, true)
        }
        TextButton {
            visible: !!Store.capabilities.artistRadio
            text: Api.t("radio_station_col")
            icon: "radio"
            kind: "outlined"
            onClicked: Store.play({ artistRadio: { key: page.artistKey } })
        }
        IconButton {
            id: more
            icon: "more"
            tip: qsTr("More")
            onClicked: Nav.menu(Nav.headerMenu(Nav.artistMenu({ key: page.artistKey, name: page.info ? page.info.name : page.name })), more, 0, more.height + 4)
        }
    }

    ColumnLayout {
        Layout.fillWidth: true
        visible: page.tracks.length > 0
        spacing: 8
        AppText {
            Layout.leftMargin: Theme.spacing.extraLarge
            text: Api.t("search_filter_songs")
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.title
            font.weight: Font.Bold
        }
        TrackColumn {
            primaryList: true
            canDelete: !!Store.capabilities.deleteFromDisk
            tracks: page.expanded ? page.tracks : page.tracks.slice(0, 5)
            context: page.expanded && page.tracks.length === page.trackTotal ? { artistKey: page.artistKey } : null
        }
        RowLayout {
            Layout.leftMargin: Theme.spacing.extraLarge
            spacing: 4
            TextButton {
                visible: page.tracks.length > 5
                kind: "text"
                text: page.expanded ? Api.t("discover_show_less") : Api.t("discover_show_more")
                onClicked: page.expanded = !page.expanded
            }
            TextButton {
                visible: page.expanded && page.trackTotal > page.tracks.length
                kind: "text"
                text: qsTr("Show all %1").arg(page.trackTotal)
                onClicked: Api.all("GetArtistTracks", { key: page.artistKey },
                    reply => ({ items: reply.items || [], total: reply.total || 0 }), items => page.tracks = items)
            }
        }
    }

    Shelf {
        Layout.fillWidth: true
        visible: page.albums.length > 0
        title: Api.t("albums")
        model: page.albums
        delegate: AlbumTile {}
    }

    ColumnLayout {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: !!page.about && !!page.about.biography
        spacing: 10
        AppText {
            text: qsTr("About %1").arg(page.info ? page.info.name : page.name)
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.title
            font.weight: Font.Bold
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
            spacing: 4
            TextButton {
                kind: "text"
                text: page.bioOpen ? qsTr("Less") : qsTr("More")
                onClicked: page.bioOpen = !page.bioOpen
            }
            TextButton {
                visible: !!page.about && !!page.about.link
                kind: "text"
                icon: "open_new"
                text: qsTr("Read more")
                onClicked: Qt.openUrlExternally(page.about.link)
            }
        }
    }

    ColumnLayout {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: UiPrefs.values.similarArtists && page.others.length > 0
        spacing: 12
        AppText {
            text: Api.t("similar_artists")
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.title
            font.weight: Font.Bold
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

    PluginPanels {
        place: "PANEL_PLACE_ARTIST"
        target: page.artistKey ? { artistKey: page.artistKey } : ({})
    }
}
