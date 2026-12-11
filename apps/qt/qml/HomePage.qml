import QtQuick
import QtQuick.Layouts

/// Home: the album you were last in, large, then what you have been playing and what is new.
/// The Kopuz look opens instead on the song that is playing, a banner of the album when nothing
/// is, and the albums you were in as cards to listen to now.
ScrollPage {
    id: page
    topPadding: Theme.material ? 0 : 28
    readonly property bool kopuz: !Theme.material
    readonly property int upcoming: Math.max(0, Store.queueLength - Store.queueIndex - 1)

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

    ContinueCard {
        visible: page.kopuz && !!Store.track
    }

    Banner {
        visible: page.kopuz && !Store.track && !!page.lead
        album: page.lead
    }

    ColumnLayout {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: page.kopuz && page.jumpBackIn.length > 0
        spacing: 14
        Text {
            text: qsTr("Listen now")
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.title
            font.weight: Font.Bold
        }
        GridLayout {
            Layout.fillWidth: true
            columns: page.width > 1100 ? 3 : page.width > 700 ? 2 : 1
            columnSpacing: 16
            rowSpacing: 16
            Repeater {
                model: page.kopuz ? page.jumpBackIn.slice(0, page.width > 1100 ? 9 : 6) : []
                delegate: ListenCard {}
            }
        }
    }

    Item {
        Layout.fillWidth: true
        Layout.preferredHeight: 64
        visible: !page.lead && !page.kopuz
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
        visible: !!page.lead && !page.kopuz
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
        visible: page.jumpBackIn.length > 1 && !page.kopuz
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
        title: page.kopuz ? qsTr("Recently Added") : qsTr("Recently added")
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

    /// The song that is playing, to pick up where it is: its cover, how many songs follow, and
    /// play or pause.
    component ContinueCard: Rectangle {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        implicitHeight: 178
        radius: Theme.rounding.large
        color: Theme.surfaceContainerLow
        border.width: 1
        border.color: Theme.outlineVariant

        MouseArea {
            anchors.fill: parent
            cursorShape: Qt.PointingHandCursor
            onClicked: Nav.nowPlaying = true
        }

        RowLayout {
            anchors.fill: parent
            anchors.margins: 22
            spacing: 22
            Cover {
                Layout.preferredWidth: 132
                Layout.preferredHeight: 132
                artwork: Store.track ? Store.track.artwork || null : null
                radius: Theme.rounding.normal
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 4
                Text {
                    text: qsTr("Continue")
                    color: Theme.primary
                    font.pixelSize: Theme.font.smaller
                    font.weight: Font.Bold
                }
                Text {
                    Layout.fillWidth: true
                    text: Store.track ? Store.track.title : ""
                    color: Theme.m3onSurface
                    font.pixelSize: Theme.font.headline - 4
                    font.weight: Font.Bold
                    elide: Text.ElideRight
                }
                RowLayout {
                    spacing: 8
                    Text {
                        text: Store.track ? Store.track.artist : ""
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.normal
                    }
                    Text {
                        visible: page.upcoming > 0
                        text: qsTr("%1 left").arg(page.upcoming)
                        color: Theme.alpha(Theme.m3onSurfaceVariant, 0.6)
                        font.pixelSize: Theme.font.normal
                    }
                }
            }
            TextButton {
                kind: "tonal"
                height_: 44
                icon: Store.playing ? "pause" : "play"
                text: Store.playing ? qsTr("Pause") : qsTr("Play")
                onClicked: Store.toggle()
            }
        }
    }

    /// An album as the page's banner: its cover across the width under a dark wash from the left,
    /// its title large, and a white pill to start it.
    component Banner: Item {
        id: banner
        property var album: null
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        implicitHeight: 340

        Cover {
            anchors.fill: parent
            artwork: banner.album ? banner.album.artwork || null : null
            hq: true
            radius: Theme.rounding.large
        }
        Rectangle {
            anchors.fill: parent
            radius: Theme.rounding.large
            gradient: Gradient {
                orientation: Gradient.Horizontal
                GradientStop { position: 0; color: Qt.rgba(0, 0, 0, 0.95) }
                GradientStop { position: 0.5; color: Qt.rgba(0, 0, 0, 0.95) }
                GradientStop { position: 1; color: Qt.rgba(0, 0, 0, 0.2) }
            }
        }
        Rectangle {
            anchors.fill: parent
            color: "transparent"
            radius: Theme.rounding.large
            border.width: 1
            border.color: Theme.outlineVariant
        }
        ColumnLayout {
            anchors.left: parent.left
            anchors.leftMargin: 48
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width * 0.6
            spacing: 0
            Text {
                Layout.fillWidth: true
                Layout.bottomMargin: 14
                text: banner.album ? banner.album.title : ""
                color: "#ffffff"
                font.pixelSize: page.width > 900 ? 48 : 30
                font.weight: Font.DemiBold
                maximumLineCount: 2
                wrapMode: Text.Wrap
                elide: Text.ElideRight
            }
            Text {
                Layout.fillWidth: true
                Layout.bottomMargin: 28
                visible: !!banner.album && !!banner.album.artist
                text: banner.album ? qsTr("by %1").arg(banner.album.artist) : ""
                color: Qt.rgba(1, 1, 1, 0.85)
                font.pixelSize: Theme.font.large
                font.weight: Font.Medium
                elide: Text.ElideRight
            }
            RowLayout {
                spacing: 14
                TextButton {
                    height_: 44
                    icon: "play"
                    text: qsTr("Start listening")
                    onClicked: Store.play({ album: { id: banner.album.id } })
                }
                IconButton {
                    icon: "open_new"
                    size: 44
                    iconColor: "#ffffff"
                    tip: qsTr("Open")
                    onClicked: Nav.openAlbum(banner.album.id, banner.album.title)
                }
            }
        }
    }

    /// An album to listen to now: a card with its cover, title and artist, and its menu.
    component ListenCard: Rectangle {
        id: card
        required property var modelData
        Layout.fillWidth: true
        Layout.preferredWidth: 1
        implicitHeight: 72
        radius: Theme.rounding.large
        color: area.containsMouse ? Theme.surfaceContainerHigh : Theme.surfaceContainerLow
        border.width: 1
        border.color: Theme.outlineVariant

        MouseArea {
            id: area
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onClicked: mouse => {
                if (mouse.button === Qt.RightButton)
                    Nav.menu(Nav.albumMenu(card.modelData), card, mouse.x, mouse.y)
                else
                    Nav.openAlbum(card.modelData.id, card.modelData.title)
            }
            onDoubleClicked: Store.play({ album: { id: card.modelData.id } })
        }
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 12
            anchors.rightMargin: 8
            spacing: 12
            Cover {
                Layout.preferredWidth: 48
                Layout.preferredHeight: 48
                artwork: card.modelData.artwork || null
                radius: Theme.rounding.small
                Rectangle {
                    anchors.fill: parent
                    radius: parent.radius
                    visible: area.containsMouse
                    color: Qt.rgba(0, 0, 0, 0.45)
                    Icon {
                        anchors.centerIn: parent
                        name: "play"
                        size: 22
                        color: "#ffffff"
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: Store.play({ album: { id: card.modelData.id } })
                    }
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2
                Text {
                    Layout.fillWidth: true
                    text: card.modelData.title
                    color: Theme.m3onSurface
                    font.pixelSize: Theme.font.larger
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                }
                Text {
                    Layout.fillWidth: true
                    text: card.modelData.artist || ""
                    color: Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.normal
                    elide: Text.ElideRight
                }
            }
            IconButton {
                id: dots
                icon: "more_horiz"
                size: 30
                tip: qsTr("More")
                onClicked: Nav.menu(Nav.albumMenu(card.modelData), dots, 0, dots.height + 4)
            }
        }
    }
}
