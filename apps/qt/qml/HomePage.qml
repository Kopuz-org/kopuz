import QtQuick
import QtQuick.Layouts

/// Home: the album you were last in, large, then what you have been playing and what is new.
ScrollPage {
    id: page
    topPadding: 0

    property var recents: []
    property var jumpBackIn: []
    property var added: []
    property bool loaded: false

    readonly property var lead: jumpBackIn.length > 0 ? jumpBackIn[0] : added.length > 0 ? added[0] : null
    readonly property int stamp: Store.generation("TABLE_RECENTS") + Store.generation("TABLE_ALBUMS")

    onStampChanged: load()
    Component.onCompleted: load()

    function load() {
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
                page.jumpBackIn = wanted.map(id => byId[id]).filter(album => !!album)
                page.loaded = true
            }, () => page.loaded = true)
        }, () => page.loaded = true)
        Api.call("GetRecentlyAddedAlbums", { limit: 20 }, reply => page.added = reply.albums || [], () => {})
    }

    Item {
        Layout.fillWidth: true
        Layout.preferredHeight: 64
        visible: !page.lead
        Text {
            anchors.left: parent.left
            anchors.leftMargin: Theme.spacing.extraLarge
            anchors.bottom: parent.bottom
            text: qsTr("Home")
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.display
            font.weight: Font.Bold
        }
    }

    Hero {
        visible: !!page.lead
        artwork: page.lead ? page.lead.artwork || null : null
        kicker: page.jumpBackIn.length > 0 ? qsTr("Jump back in") : qsTr("Recently added")
        title: page.lead ? page.lead.title : ""
        subtitle: page.lead ? page.lead.artist : ""
        detail: page.lead && page.lead.year ? String(page.lead.year) : ""
        implicitHeight: 360

        TextButton {
            text: qsTr("Play")
            icon: "play"
            onClicked: Store.play({ album: { id: page.lead.id } })
        }
        TextButton {
            text: qsTr("Shuffle")
            icon: "shuffle"
            kind: "tonal"
            onClicked: Store.play({ album: { id: page.lead.id } }, null, true)
        }
        TextButton {
            text: qsTr("Open")
            kind: "outlined"
            onClicked: Nav.openAlbum(page.lead.id, page.lead.title)
        }
    }

    Shelf {
        Layout.fillWidth: true
        visible: page.jumpBackIn.length > 1
        title: qsTr("Jump back in")
        model: page.jumpBackIn.slice(1)
        delegate: AlbumTile {}
    }

    ColumnLayout {
        Layout.fillWidth: true
        visible: page.recents.length > 0
        spacing: 8
        Text {
            Layout.leftMargin: Theme.spacing.extraLarge
            text: qsTr("Recently played")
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
                    showsAlbum: false
                    onPlay: Store.playTracks(page.recents, index)
                    onMenu: (x, y) => Nav.menu(Nav.trackMenu(modelData), recent, x, y)
                }
            }
        }
    }

    Shelf {
        Layout.fillWidth: true
        visible: page.added.length > 0
        title: qsTr("Recently added")
        model: page.added
        delegate: AlbumTile {}
    }

    Loading {
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: 120
        visible: !page.loaded && !page.lead
    }

    Text {
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: 120
        visible: page.loaded && !page.lead && page.recents.length === 0
        text: qsTr("Nothing played yet. Your library is waiting.")
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.large
    }
}
