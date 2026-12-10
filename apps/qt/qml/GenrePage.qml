import QtQuick
import QtQuick.Layouts

/// Every song tagged with one genre, playable as the genre so the queue follows the library.
ScrollPage {
    id: page
    property string genre
    property var tracks: []
    property bool loaded: false
    readonly property var context: ({ genre: { name: page.genre } })

    Component.onCompleted: load()
    readonly property int stamp: Store.generation("TABLE_TRACKS")
    onStampChanged: load()

    function load() {
        Api.all("GetGenreTracks", { genre: genre }, reply => ({ items: reply.items || [], total: reply.total || 0 }), items => {
            page.tracks = items
            page.loaded = true
        })
    }

    Rectangle {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        implicitHeight: 180
        radius: Theme.rounding.extraLarge
        color: GenreColors.of(page.genre)
        ColumnLayout {
            anchors.left: parent.left
            anchors.bottom: parent.bottom
            anchors.margins: 28
            spacing: 4
            Text {
                text: qsTr("Genre")
                color: Qt.rgba(1, 1, 1, 0.8)
                font.pixelSize: Theme.font.normal
                font.weight: Font.DemiBold
            }
            Text {
                text: page.genre
                color: "white"
                font.pixelSize: Theme.font.display
                font.weight: Font.Bold
            }
            Text {
                visible: page.loaded
                text: Api.plural(qsTr("%1 song"), qsTr("%1 songs"), page.tracks.length)
                color: Qt.rgba(1, 1, 1, 0.8)
                font.pixelSize: Theme.font.normal
            }
        }
    }

    RowLayout {
        Layout.leftMargin: Theme.spacing.extraLarge
        spacing: 8
        TextButton {
            text: qsTr("Play")
            icon: "play"
            disabled: page.tracks.length === 0
            onClicked: Store.play(page.context)
        }
        TextButton {
            text: qsTr("Shuffle")
            icon: "shuffle"
            kind: "tonal"
            disabled: page.tracks.length === 0
            onClicked: Store.play(page.context, null, true)
        }
    }

    TrackColumn {
        tracks: page.tracks
        context: page.context
    }

    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: !page.loaded
    }
}
