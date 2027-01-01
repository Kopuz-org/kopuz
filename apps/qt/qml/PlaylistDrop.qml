import QtQuick

DropArea {
    id: zone
    required property var playlist
    anchors.fill: parent
    enabled: !!playlist && Store.canEditPlaylists
    keys: ["tracks"]
    onDropped: event => {
        if (!event.source?.collect)
            return
        const destination = playlist
        event.acceptProposedAction()
        event.source.collect(rows => Nav.addTracks(destination, rows.map(row => row.key)))
    }

    Rectangle {
        anchors.fill: parent
        visible: zone.containsDrag
        radius: Theme.rounding.normal
        border.color: Theme.primaryIndicator
        border.width: Theme.unit / 2
        color: Theme.alpha(Theme.primary, 0.12)
    }
}
