import QtQuick
import QtQuick.Layouts

/// A source's own page for an album, playlist, artist or mood: its songs and shelves as the source
/// lays them out, with more loaded as the page nears its end.
ScrollPage {
    id: page
    topPadding: 0
    property string kind
    property string itemId
    property string title
    property var detail: null
    property var tracks: []
    property var shelves: []
    property string continuation: ""
    property bool loading: false

    Component.onCompleted: load("")

    function load(after) {
        if (loading)
            return
        loading = true
        const request = { kind: kind, id: itemId }
        if (after)
            request.continuation = after
        Api.call("GetCatalogDetail", request, reply => {
            page.loading = false
            if (after && after !== page.continuation)
                return
            if (!after)
                page.detail = reply
            page.tracks = after ? page.tracks.concat(reply.tracks || []) : reply.tracks || []
            page.shelves = after ? page.shelves.concat(reply.shelves || []) : reply.shelves || []
            page.continuation = reply.continuation || ""
        }, error => {
            page.loading = false
            Store.raise(error.message, "NOTICE_LEVEL_ERROR")
        })
    }

    onContentYChanged: {
        if (continuation && !loading && contentY + height > contentHeight - 600)
            load(continuation)
    }

    readonly property var playContext: !detail ? null
        : kind === "CATALOG_ITEM_ALBUM" ? { album: { id: detail.playbackId || itemId } }
        : kind === "CATALOG_ITEM_PLAYLIST" ? { playlist: { id: detail.playbackId || itemId } }
        : null

    Hero {
        artwork: page.detail ? page.detail.artwork || null : null
        round: page.kind === "CATALOG_ITEM_ARTIST"
        icon: page.kind === "CATALOG_ITEM_ARTIST" ? "person" : page.kind === "CATALOG_ITEM_PLAYLIST" ? "playlist" : "album"
        kicker: page.kind === "CATALOG_ITEM_ARTIST" ? qsTr("Artist") : page.kind === "CATALOG_ITEM_PLAYLIST" ? qsTr("Playlist") : page.kind === "CATALOG_ITEM_ALBUM" ? qsTr("Album") : ""
        title: page.detail ? page.detail.title : page.title
        subtitle: page.detail ? page.detail.subtitle || page.detail.owner || "" : ""
        detail: page.detail ? [page.detail.year || "", page.detail.monthlyListeners || "", page.detail.plays || ""].filter(part => !!part).join("  ·  ") : ""

        TextButton {
            visible: page.tracks.length > 0
            text: qsTr("Play")
            icon: "play"
            onClicked: page.playContext ? Store.play(page.playContext) : Store.playTracks(page.tracks, 0)
        }
        TextButton {
            visible: page.tracks.length > 0
            text: qsTr("Shuffle")
            icon: "shuffle"
            kind: "tonal"
            onClicked: page.playContext ? Store.play(page.playContext, null, true) : Store.playTracks(page.tracks, 0, true)
        }
    }

    Text {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: !!(page.detail && page.detail.description)
        text: page.detail && page.detail.description || ""
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.normal
        wrapMode: Text.Wrap
        maximumLineCount: 4
        elide: Text.ElideRight
    }

    TrackColumn {
        visible: page.tracks.length > 0
        tracks: page.tracks
        context: page.playContext
        numbered: page.kind === "CATALOG_ITEM_ALBUM"
        showsAlbum: page.kind !== "CATALOG_ITEM_ALBUM"
    }

    CatalogShelves {
        model: page.shelves
    }

    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: page.loading
    }
}
