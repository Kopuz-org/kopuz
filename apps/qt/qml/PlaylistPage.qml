import QtQuick
import QtQuick.Layouts

/// A playlist: its songs in order, each removable when the source allows it.
ScrollPage {
    id: page
    topPadding: 0
    property string playlistId
    property string title
    property var tracks: []
    property var positions: []
    property bool loaded: false

    readonly property var playlist: Store.playlists.find(item => item.id === playlistId) || null
    readonly property bool editable: Store.capabilities.playlists === "PLAYLIST_CAPABILITY_ADD_REMOVE" || Store.capabilities.playlists === "PLAYLIST_CAPABILITY_REORDER"
    readonly property real totalMs: tracks.reduce((sum, track) => sum + (track.durationMs || 0), 0)

    onPlaylistChanged: load()
    Component.onCompleted: load()

    /// Fetch the playlist's songs by key, remembering which playlist index each shown row is, so a
    /// removal names the right entry even when a key could not be resolved.
    function load() {
        const keys = playlist ? playlist.trackKeys || [] : []
        if (keys.length === 0) {
            tracks = []
            positions = []
            loaded = !!playlist
            return
        }
        Api.call("GetTracksByKeys", { keys: keys }, reply => {
            const byKey = {}
            for (const track of reply.items || [])
                byKey[track.key] = track
            const shown = []
            const at = []
            keys.forEach((key, index) => {
                if (byKey[key]) {
                    shown.push(byKey[key])
                    at.push(index)
                }
            })
            page.tracks = shown
            page.positions = at
            page.loaded = true
        }, () => page.loaded = true)
    }

    Hero {
        artwork: page.playlist && page.playlist.artwork ? page.playlist.artwork : page.tracks.length > 0 ? page.tracks[0].artwork || null : null
        icon: "playlist"
        kicker: qsTr("Playlist")
        title: page.playlist ? page.playlist.name : page.title
        detail: [page.tracks.length > 0 ? Api.plural(qsTr("%1 song"), qsTr("%1 songs"), page.tracks.length) : "", page.totalMs > 0 ? Api.clock(page.totalMs) : ""]
            .filter(part => !!part).join("  ·  ")

        TextButton {
            text: qsTr("Play")
            icon: "play"
            disabled: page.tracks.length === 0
            onClicked: Store.play({ playlist: { id: page.playlistId } })
        }
        TextButton {
            text: qsTr("Shuffle")
            icon: "shuffle"
            kind: "tonal"
            disabled: page.tracks.length === 0
            onClicked: Store.play({ playlist: { id: page.playlistId } }, null, true)
        }
        TextButton {
            visible: !!Store.capabilities.playlistRadio
            text: qsTr("Station")
            icon: "radio"
            kind: "outlined"
            onClicked: Store.play({ playlistRadio: { id: page.playlistId } })
        }
    }

    TrackColumn {
        tracks: page.tracks
        context: page.tracks.length === (page.playlist ? (page.playlist.trackKeys || []).length : 0) ? { "playlist": { "id": page.playlistId } } : null
        extraMenu: page.editable ? (track, index) => [{
            label: qsTr("Remove from Playlist"), icon: "remove",
            action: () => Api.call("RemovePlaylistTrack", { id: page.playlistId, index: page.positions[index] })
        }] : null
    }

    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: !page.loaded
    }

    Text {
        Layout.alignment: Qt.AlignHCenter
        visible: page.loaded && page.tracks.length === 0
        text: qsTr("This playlist is empty")
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.large
    }
}
