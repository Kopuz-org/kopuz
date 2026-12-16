import QtQuick
import QtQuick.Layouts

ScrollPage {
    id: page
    topPadding: 0
    property string albumId
    property string title
    property var album: null
    property var tracks: []
    property bool loaded: false
    property bool missing: false
    property string failure: ""
    readonly property bool broken: missing || failure !== ""

    readonly property int stamp: Store.generation("TABLE_ALBUMS") + Store.generation("TABLE_TRACKS")
    onStampChanged: load()
    Component.onCompleted: load()

    readonly property real totalMs: tracks.reduce((sum, track) => sum + (track.durationMs || 0), 0)

    function load() {
        let pending = 2
        page.missing = false
        page.failure = ""
        const settle = () => {
            pending -= 1
            if (pending !== 0 || page.album || page.tracks.length > 0)
                return
            if (page.albumId && Store.capabilities.discover)
                Nav.replace("CatalogPage", { kind: "CATALOG_ITEM_ALBUM", itemId: page.albumId, title: page.title })
            else if (page.failure === "")
                page.missing = true
        }
        Api.call("GetAlbum", { id: albumId }, reply => {
            page.album = reply.album || null
            settle()
        }, settle)
        Api.all("GetAlbumTracks", { id: albumId }, reply => ({ items: reply.items || [], total: reply.total || 0 }), items => {
            page.tracks = items
            page.loaded = true
            settle()
        }, error => {
            page.failure = error.message || qsTr("Something went wrong")
            page.loaded = true
            settle()
        })
    }

    EmptyState {
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: 120
        visible: page.broken
        error: page.failure !== ""
        icon: "album"
        title: page.failure !== "" ? qsTr("Couldn't load this album") : Api.t("album_not_found")
        detail: page.failure !== "" ? page.failure : qsTr("It may have been removed from the library or the source.")
        actionLabel: page.failure !== "" ? qsTr("Try Again") : qsTr("Go Back")
        onAction: page.failure !== "" ? page.load() : Nav.back()
    }

    Hero {
        visible: !page.broken
        artwork: page.album ? page.album.artwork || null : page.tracks.length > 0 ? page.tracks[0].artwork || null : null
        kicker: Api.t("album")
        title: page.album ? page.album.title : page.title
        subtitle: page.album ? page.album.artist : ""
        detail: [page.album && page.album.year ? String(page.album.year) : "", page.album ? page.album.genre : "",
            page.tracks.length > 0 ? Api.plural(qsTr("%1 song"), qsTr("%1 songs"), page.tracks.length) : "", page.totalMs > 0 ? Api.clock(page.totalMs) : ""]
            .filter(part => !!part).join("  ·  ")

        TextButton {
            text: Api.t("play")
            icon: "play"
            disabled: page.tracks.length === 0
            onClicked: Store.play({ album: { id: page.albumId } })
        }
        TextButton {
            text: Api.t("shuffle")
            icon: "shuffle"
            kind: "tonal"
            disabled: page.tracks.length === 0
            onClicked: Store.play({ album: { id: page.albumId } }, null, true)
        }
        IconButton {
            visible: page.tracks.length > 0
            icon: "check"
            toggle: true
            objectName: "pickAll"
            checked: column.selection.everything
            tip: Api.t(checked ? "deselect_all_tracks" : "select_all_tracks")
            onClicked: checked ? column.selection.clear() : column.selection.all()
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
        primaryList: true
        canDelete: !!Store.capabilities.deleteFromDisk
        id: column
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
