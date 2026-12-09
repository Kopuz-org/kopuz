import QtQuick
import QtQuick.Layouts
import QtQuick.Effects

/// The full-window player: the cover large over a blurred wash of itself, the transport under it,
/// and the lyrics beside it when the window is wide enough.
Rectangle {
    id: player
    color: Theme.surface

    Playhead { id: playhead }

    Item {
        anchors.fill: parent
        clip: true
        Image {
            id: wash
            anchors.centerIn: parent
            width: Math.max(parent.width, parent.height) * 1.3
            height: width
            source: Api.art(Store.track ? Store.track.artwork || null : null, false)
            sourceSize: Qt.size(128, 128)
            fillMode: Image.PreserveAspectCrop
            asynchronous: true
            visible: false
        }
        MultiEffect {
            anchors.fill: wash
            source: wash
            blurEnabled: true
            blur: 1
            blurMax: 64
            saturation: 0.3
            brightness: -0.25
            opacity: 0.8
        }
        Rectangle {
            anchors.fill: parent
            color: Theme.alpha(Theme.surface, 0.55)
        }
    }

    IconButton {
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.margins: 20
        icon: "expand_more"
        kind: "tonal"
        size: 48
        tip: qsTr("Close")
        onClicked: Nav.nowPlaying = false
    }

    Row {
        anchors.top: parent.top
        anchors.right: parent.right
        anchors.margins: 20
        spacing: 4
        IconButton {
            icon: "lyrics"
            size: 44
            toggle: true
            checked: Nav.pane === "lyrics"
            onClicked: Nav.togglePane("lyrics")
        }
        IconButton {
            icon: "queue"
            size: 44
            toggle: true
            checked: Nav.pane === "queue"
            onClicked: Nav.togglePane("queue")
        }
    }

    RowLayout {
        anchors.fill: parent
        anchors.margins: 40
        anchors.topMargin: 84
        anchors.bottomMargin: 24
        spacing: 56

        ColumnLayout {
            id: column
            Layout.fillHeight: true
            Layout.fillWidth: !lyrics.visible
            Layout.preferredWidth: lyrics.visible ? Math.min(520, player.width * 0.42) : -1
            Layout.maximumWidth: 640
            Layout.alignment: Qt.AlignHCenter
            spacing: 18

            Item {
                id: room
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.minimumHeight: 120

                Cover {
                    id: art
                    anchors.centerIn: parent
                    width: Math.min(room.width, room.height)
                    height: width
                    artwork: Store.track ? Store.track.artwork || null : null
                    hq: true
                    radius: Theme.rounding.extraLarge
                    scale: Store.playing ? 1 : 0.92
                    Behavior on scale {
                        NumberAnimation { duration: Theme.anim.defaultSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.defaultSpatial }
                    }
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 4
                RowLayout {
                    Layout.fillWidth: true
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        Text {
                            Layout.fillWidth: true
                            text: Store.track ? Store.track.title : ""
                            color: Theme.m3onSurface
                            font.pixelSize: Theme.font.headline
                            font.weight: Font.Bold
                            elide: Text.ElideRight
                        }
                        Text {
                            Layout.fillWidth: true
                            text: Store.track ? Store.track.artist : ""
                            color: Theme.m3onSurfaceVariant
                            font.pixelSize: Theme.font.large
                            elide: Text.ElideRight
                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: Nav.openArtistOf(Store.track)
                            }
                        }
                    }
                    IconButton {
                        visible: !!Store.track
                        icon: Store.track && Store.isFavorite(Store.track.key) ? "favorite" : "favorite_border"
                        iconColor: Store.track && Store.isFavorite(Store.track.key) ? Theme.tertiary : Theme.m3onSurfaceVariant
                        size: 48
                        onClicked: Store.setFavorite(Store.track.key, !Store.isFavorite(Store.track.key))
                    }
                }

                WavySlider {
                    Layout.fillWidth: true
                    Layout.topMargin: 10
                    hit: 33.6
                    value: playhead.fraction
                    wavy: Store.playing
                    disabled: !Store.track || Store.durationMs <= 0
                    onMoved: value => playhead.scrub = value * Store.durationMs
                    onCommitted: value => {
                        Store.seek(value * Store.durationMs)
                        playhead.scrub = -1
                    }
                }
                RowLayout {
                    Layout.fillWidth: true
                    Text {
                        text: Api.clock(playhead.shown)
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.smaller
                        font.features: { "tnum": 1 }
                    }
                    Item { Layout.fillWidth: true }
                    Text {
                        text: "-" + Api.clock(Math.max(0, Store.durationMs - playhead.shown))
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.smaller
                        font.features: { "tnum": 1 }
                    }
                }
            }

            RowLayout {
                Layout.alignment: Qt.AlignHCenter
                Layout.bottomMargin: 8
                spacing: 16
                IconButton {
                    icon: "shuffle"
                    size: 44
                    toggle: true
                    checked: Store.shuffle
                    onClicked: Store.toggleShuffle()
                }
                IconButton {
                    icon: "previous"
                    kind: "tonal"
                    size: 56
                    onClicked: Store.previous()
                }
                PlayBlob {
                    size: 64
                    disabled: !Store.track
                }
                IconButton {
                    icon: "next"
                    kind: "tonal"
                    size: 56
                    onClicked: Store.next()
                }
                IconButton {
                    icon: Store.loop === "LOOP_MODE_TRACK" ? "repeat_one" : "repeat"
                    size: 44
                    toggle: true
                    checked: Store.loop !== "LOOP_MODE_NONE"
                    onClicked: Store.cycleLoop()
                }
            }
        }

        LyricsView {
            id: lyrics
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: player.width > 1000 && Nav.pane !== "lyrics"
            fontSize: Theme.font.headline
        }
    }
}
