import QtQuick
import QtQuick.Layouts

/// An artist: their picture, their most played songs and their albums.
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

    readonly property int stamp: Store.generation("TABLE_ARTISTS") + Store.generation("TABLE_ALBUMS")
    onStampChanged: load()
    Component.onCompleted: load()

    function load() {
        Api.call("GetArtist", { key: artistKey }, reply => page.info = reply.info || null, () => {})
        about = null
        similar = []
        if (Store.capabilities.artistInfo)
            Api.call("GetArtistInfo", { key: artistKey }, reply => page.about = reply.about || null, () => {})
        if (name)
            Api.call("GetSimilarArtists", { name: name }, reply => page.similar = reply.artists || [], () => {})
        Api.call("GetArtistTracks", { key: artistKey, page: { limit: 50 } }, reply => page.tracks = reply.items || [], () => {})
        Api.all("GetAlbums", { query: { artistKey: artistKey, sort: [{ field: "ALBUM_ORDER_FIELD_YEAR", descending: true }] } },
            reply => ({ items: reply.albums || [], total: reply.total || 0 }), items => page.albums = items, () => {})
    }

    Hero {
        artwork: page.info ? page.info.artwork || null : null
        round: true
        icon: "person"
        kicker: qsTr("Artist")
        title: page.info ? page.info.name : page.name
        detail: page.info ? [page.info.albumCount ? Api.plural(qsTr("%1 album"), qsTr("%1 albums"), page.info.albumCount) : "",
            page.info.trackCount ? Api.plural(qsTr("%1 song"), qsTr("%1 songs"), page.info.trackCount) : ""].filter(part => !!part).join("  ·  ") : ""

        TextButton {
            text: qsTr("Play")
            icon: "play"
            onClicked: Store.play({ artistKey: page.artistKey })
        }
        TextButton {
            text: qsTr("Shuffle")
            icon: "shuffle"
            kind: "tonal"
            onClicked: Store.play({ artistKey: page.artistKey }, null, true)
        }
        TextButton {
            visible: !!Store.capabilities.artistRadio
            text: qsTr("Station")
            icon: "radio"
            kind: "outlined"
            onClicked: Store.play({ artistRadio: { key: page.artistKey } })
        }
    }

    ColumnLayout {
        Layout.fillWidth: true
        visible: page.tracks.length > 0
        spacing: 8
        Text {
            Layout.leftMargin: Theme.spacing.extraLarge
            text: qsTr("Songs")
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.title
            font.weight: Font.Bold
        }
        TrackColumn {
            tracks: page.tracks.slice(0, page.expanded ? 50 : 5)
        }
        TextButton {
            Layout.leftMargin: Theme.spacing.extraLarge
            visible: page.tracks.length > 5
            kind: "text"
            text: page.expanded ? qsTr("Show less") : qsTr("Show more")
            onClicked: page.expanded = !page.expanded
        }
    }

    Shelf {
        Layout.fillWidth: true
        visible: page.albums.length > 0
        title: qsTr("Albums")
        model: page.albums
        delegate: AlbumTile {}
    }

    ColumnLayout {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: !!page.about && !!page.about.biography
        spacing: 10
        Text {
            text: qsTr("About %1").arg(page.info ? page.info.name : page.name)
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.title
            font.weight: Font.Bold
        }
        Text {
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
        visible: page.others.length > 0
        spacing: 12
        Text {
            text: qsTr("Similar artists")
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
