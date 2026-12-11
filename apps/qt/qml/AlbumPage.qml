import QtQuick
import QtQuick.Layouts

/// An album: its cover and title large, then its songs by number.
ScrollPage {
    id: page
    topPadding: 0
    property string albumId
    property string title
    property var album: null
    property var tracks: []
    property bool loaded: false

    readonly property int stamp: Store.generation("TABLE_ALBUMS") + Store.generation("TABLE_TRACKS")
    onStampChanged: load()
    Component.onCompleted: load()

    readonly property real totalMs: tracks.reduce((sum, track) => sum + (track.durationMs || 0), 0)

    function load() {
        Api.call("GetAlbum", { id: albumId }, reply => page.album = reply.album || null, () => {})
        Api.all("GetAlbumTracks", { id: albumId }, reply => ({ items: reply.items || [], total: reply.total || 0 }), items => {
            page.tracks = items
            page.loaded = true
        }, () => page.loaded = true)
    }

    Hero {
        artwork: page.album ? page.album.artwork || null : page.tracks.length > 0 ? page.tracks[0].artwork || null : null
        kicker: qsTr("Album")
        title: page.album ? page.album.title : page.title
        subtitle: page.album ? page.album.artist : ""
        detail: [page.album && page.album.year ? String(page.album.year) : "", page.album ? page.album.genre : "",
            page.tracks.length > 0 ? Api.plural(qsTr("%1 song"), qsTr("%1 songs"), page.tracks.length) : "", page.totalMs > 0 ? Api.clock(page.totalMs) : ""]
            .filter(part => !!part).join("  ·  ")

        TextButton {
            text: qsTr("Play")
            icon: "play"
            disabled: page.tracks.length === 0
            onClicked: Store.play({ album: { id: page.albumId } })
        }
        TextButton {
            text: qsTr("Shuffle")
            icon: "shuffle"
            kind: "tonal"
            disabled: page.tracks.length === 0
            onClicked: Store.play({ album: { id: page.albumId } }, null, true)
        }
        IconButton {
            id: more
            icon: Theme.material ? "more" : "more_horiz"
            kind: "outlined"
            tip: qsTr("More")
            onClicked: Nav.menu(Nav.albumMenu(page.album || { id: page.albumId }), more, 0, more.height)
        }
    }

    TrackColumn {
        tracks: page.tracks
        context: { "album": { "id": page.albumId } }
        numbered: true
        showsAlbum: false
    }

    PluginPanels {
        place: "PANEL_PLACE_ALBUM"
        target: page.albumId ? { albumId: page.albumId } : ({})
    }

    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: !page.loaded
    }
}
