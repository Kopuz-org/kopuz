import QtQuick
import QtQuick.Layouts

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
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.margins: 28
            spacing: 4
            AppText {
                text: Api.t("genre")
                color: Qt.rgba(1, 1, 1, 0.8)
                font.pixelSize: Theme.font.normal
                font.weight: Font.DemiBold
            }
            AppText {
                Layout.fillWidth: true
                text: page.genre
                color: "white"
                font.pixelSize: Theme.font.display
                font.weight: Font.Bold
                elide: Text.ElideRight
            }
            AppText {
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
            text: Api.t("play")
            icon: "play"
            disabled: page.tracks.length === 0
            onClicked: Store.play(page.context)
        }
        TextButton {
            text: Api.t("shuffle")
            icon: "shuffle"
            kind: "tonal"
            disabled: page.tracks.length === 0
            onClicked: Store.play(page.context, null, true)
        }
    }

    TrackColumn {
        primaryList: true
        tracks: page.tracks
        context: page.context
    }

    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: !page.loaded
    }
}
