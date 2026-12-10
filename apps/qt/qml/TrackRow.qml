import QtQuick
import QtQuick.Layouts

/// A song: cover or number, title and artist, album, favorite and length. Double-click plays it;
/// right-click opens its menu.
Item {
    id: row
    property var track: ({})
    property int position: 0
    property bool numbered: false
    property bool showsAlbum: true
    /// The Kopuz look leads a row with its place in the list, as its track tables do.
    property bool indexed: !Theme.material && !numbered

    signal play
    signal menu(real x, real y)

    readonly property bool current: Store.track !== null && Store.track.key === track.key
    readonly property bool favorite: Store.isFavorite(track.key)

    implicitHeight: 56

    Rectangle {
        anchors.fill: parent
        radius: Theme.rounding.small
        color: row.current ? Theme.alpha(Theme.primary, 0.1) : "transparent"

        StateLayer {
            id: area
            radius: parent.radius
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onDoubleClicked: row.play()
            onClicked: mouse => {
                if (mouse.button === Qt.RightButton)
                    row.menu(mouse.x, mouse.y)
            }
        }
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 8
        anchors.rightMargin: 12
        spacing: 14

        Text {
            visible: row.indexed
            Layout.preferredWidth: 24
            horizontalAlignment: Text.AlignRight
            text: row.position + 1
            color: row.current ? Theme.primary : Theme.alpha(Theme.m3onSurface, 0.6)
            font.pixelSize: Theme.font.normal
            font.features: { "tnum": 1 }
        }

        Item {
            Layout.preferredWidth: row.numbered ? 28 : 40
            Layout.preferredHeight: 40

            Cover {
                anchors.fill: parent
                visible: !row.numbered
                artwork: row.track.artwork || null
                radius: Theme.rounding.small - 2
            }

            Text {
                anchors.centerIn: parent
                visible: row.numbered && !area.containsMouse && !row.current
                text: row.track.trackNumber || row.position + 1
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.normal
                font.features: { "tnum": 1 }
            }

            Rectangle {
                anchors.fill: parent
                radius: row.numbered ? width / 2 : Theme.rounding.small - 2
                color: row.numbered ? "transparent" : Theme.alpha(Theme.scrim, 0.45)
                visible: area.containsMouse || row.current

                Equalizer {
                    anchors.centerIn: parent
                    visible: row.current && Store.playing && !area.containsMouse
                    color: row.numbered ? Theme.primary : "white"
                }
                Icon {
                    anchors.centerIn: parent
                    visible: area.containsMouse || !Store.playing
                    name: "play"
                    size: 20
                    color: row.numbered ? Theme.primary : "white"
                }
                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: row.play()
                }
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.preferredWidth: 3
            spacing: 2

            Text {
                Layout.fillWidth: true
                text: row.track.title || ""
                color: row.current ? Theme.primary : Theme.m3onSurface
                font.pixelSize: Theme.font.larger
                font.weight: row.current ? Font.DemiBold : Font.Normal
                elide: Text.ElideRight
            }
            Text {
                Layout.fillWidth: true
                text: row.track.artist || ""
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.normal
                elide: Text.ElideRight
            }
        }

        Text {
            Layout.fillWidth: true
            Layout.preferredWidth: 2
            visible: row.showsAlbum && row.width > 640
            text: row.track.album || ""
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.normal
            elide: Text.ElideRight
        }

        IconButton {
            icon: row.favorite ? "favorite" : "favorite_border"
            size: 32
            iconColor: row.favorite ? (Theme.material ? Theme.tertiary : Theme.primary) : Theme.m3onSurfaceVariant
            opacity: row.favorite || area.containsMouse || hovered ? 1 : 0
            property bool hovered: false
            onClicked: Store.setFavorite(row.track.key, !row.favorite)
        }

        Text {
            Layout.preferredWidth: 48
            horizontalAlignment: Text.AlignRight
            text: row.track.durationMs ? Api.clock(row.track.durationMs) : ""
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.normal
            font.features: { "tnum": 1 }
        }
    }
}
