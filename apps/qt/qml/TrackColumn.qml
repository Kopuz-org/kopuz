import QtQuick
import QtQuick.Layouts

/// Songs listed one under another inside a scrolling page. Playing one plays them all from it,
/// or `context` when the songs belong to an album or playlist the daemon can queue whole.
ColumnLayout {
    id: column
    property var tracks: []
    property var context: null
    property bool numbered: false
    property bool showsAlbum: true
    /// Extra menu entries for a row, such as removing it from a playlist.
    property var extraMenu: null

    Layout.fillWidth: true
    Layout.leftMargin: Theme.spacing.large
    Layout.rightMargin: Theme.spacing.large
    spacing: 0

    function playAt(index) {
        if (column.context)
            Store.play(column.context, index)
        else
            Store.playTracks(column.tracks, index)
    }

    Repeater {
        model: column.tracks
        delegate: TrackRow {
            id: row
            required property var modelData
            required property int index
            Layout.fillWidth: true
            track: modelData
            position: index
            numbered: column.numbered
            showsAlbum: column.showsAlbum
            onPlay: column.playAt(index)
            onMenu: (x, y) => {
                let entries = Nav.trackMenu(modelData, () => column.playAt(index))
                if (column.extraMenu)
                    entries = entries.concat([{ divider: true }], column.extraMenu(modelData, index))
                Nav.menu(entries, row, x, y)
            }
        }
    }
}
