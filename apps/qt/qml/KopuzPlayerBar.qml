import QtQuick
import QtQuick.Layouts

Rectangle {
    id: bar
    implicitHeight: 96
    readonly property bool narrow: width < 940
    color: Theme.surface

    Playhead { id: playhead }

    Rectangle {
        anchors.left: parent.left
        anchors.right: parent.right
        height: 1
        color: Theme.outlineVariant
    }

    CoverGlow {}

    Item {
        id: trackInfo
        anchors.left: parent.left
        anchors.leftMargin: 14
        anchors.verticalCenter: parent.verticalCenter
        width: Math.min(320, bar.width * (bar.narrow ? 0.29 : 0.28))
        height: 72

        RowLayout {
            anchors.fill: parent
            spacing: bar.narrow ? 8 : 14

            Cover {
                Layout.preferredWidth: bar.narrow ? 52 : 72
                Layout.preferredHeight: bar.narrow ? 52 : 72
                artwork: Store.track ? Store.track.artwork || null : null
                radius: 4
                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: Nav.nowPlaying = true
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 1
                AppText {
                    Layout.fillWidth: true
                    text: Store.track ? Store.track.title : qsTr("Not playing")
                    color: Theme.m3onSurface
                    font.pixelSize: Theme.font.normal + 1
                    font.weight: Font.Bold
                    elide: Text.ElideRight
                }
                Link {
                    visible: !!Store.track
                    text: Store.track ? Store.track.artist : ""
                    size: Theme.font.smaller
                    onClicked: Nav.openArtistOf(Store.track)
                }
                Link {
                    visible: !bar.narrow && !!Store.track && !!Store.track.album && !(UiPrefs.values.quality && !!UiPrefs.quality)
                    text: Store.track ? qsTr("Playing from %1").arg(Store.track.album) : ""
                    size: Theme.font.small
                    onClicked: Nav.openAlbum(Store.track.albumId, Store.track.album)
                }
                AppText {
                    Layout.fillWidth: true
                    visible: UiPrefs.values.quality && !!text
                    text: UiPrefs.quality
                    color: Theme.primary
                    font.pixelSize: Theme.font.small
                    elide: Text.ElideRight
                }
            }

            IconButton {
                visible: UiPrefs.values.favorite && !!Store.track
                icon: Store.track && Store.isFavorite(Store.track.key) ? "favorite" : "favorite_border"
                iconColor: Store.track && Store.isFavorite(Store.track.key) ? Theme.primary : Theme.m3onSurfaceVariant
                size: bar.narrow ? 26 : 32
                tip: qsTr("Favorite")
                onClicked: Store.setFavorite(Store.track.key, !Store.isFavorite(Store.track.key))
            }
        }
    }

    ColumnLayout {
        anchors.centerIn: parent
        width: Math.min(560, bar.width - Math.max(trackInfo.width, rightControls.width) * 2 - 48)
        spacing: 6

        RowLayout {
            Layout.alignment: Qt.AlignHCenter
            spacing: bar.narrow ? 8 : 14
            IconButton {
                visible: UiPrefs.values.shuffle
                icon: "shuffle"
                size: bar.narrow ? 26 : 32
                toggle: true
                checked: Store.shuffle
                tip: Api.t("shuffle")
                disabled: !Store.track
                onClicked: Store.toggleShuffle()
            }
            IconButton {
                icon: "previous"
                size: 36
                iconColor: Theme.m3onSurface
                disabled: !Store.track
                tip: qsTr("Previous")
                onClicked: Store.previous()
            }
            IconButton {
                icon: Store.playing ? "pause" : "play"
                size: 44
                iconSize: 30
                iconColor: Theme.m3onSurface
                disabled: !Store.track
                tip: Store.playing ? Api.t("pause") : Api.t("play")
                onClicked: Store.toggle()
            }
            IconButton {
                icon: "next"
                size: 36
                iconColor: Theme.m3onSurface
                disabled: !Store.track
                tip: qsTr("Next")
                onClicked: Store.next()
            }
            IconButton {
                visible: UiPrefs.values.repeat
                icon: Store.loop === "LOOP_MODE_TRACK" ? "repeat_one" : "repeat"
                size: bar.narrow ? 26 : 32
                toggle: true
                checked: Store.loop === "LOOP_MODE_QUEUE" || Store.loop === "LOOP_MODE_TRACK"
                tip: qsTr("Repeat")
                disabled: !Store.track
                onClicked: Store.cycleLoop()
            }
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: 10
            AppText {
                Layout.preferredWidth: Math.max(36, implicitWidth)
                horizontalAlignment: Text.AlignRight
                text: Api.clock(playhead.shown)
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.small
                font.features: { "tnum": 1 }
            }
            WavySlider {
                label: Api.t("seek_position")
                Layout.fillWidth: true
                active: Theme.primary
                disabled: !Store.track || Store.durationMs <= 0 || Store.track.seekable === false
                value: playhead.fraction
                onMoved: value => playhead.scrub = value * Store.durationMs
                onCommitted: value => {
                    Store.seek(value * Store.durationMs)
                    playhead.release()
                }
                onCanceled: playhead.release()
            }
            AppText {
                Layout.preferredWidth: Math.max(36, implicitWidth)
                text: Api.clock(Store.durationMs)
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.small
                font.features: { "tnum": 1 }
            }
        }
    }

    RowLayout {
        id: rightControls
        anchors.right: parent.right
        anchors.rightMargin: 16
        anchors.verticalCenter: parent.verticalCenter
        spacing: bar.narrow ? 2 : 6

        IconButton {
            id: devices
            visible: Store.connected
            icon: Nav.outputIcon(Store.output ? Store.output.kind : "")
            iconColor: Store.external || (Store.output && !Store.output.systemDefault) ? Theme.primary : Theme.m3onSurfaceVariant
            size: bar.narrow ? 26 : 32
            tip: Nav.outputTip()
            onClicked: Nav.openOutputMenu(devices)
        }
        IconButton {
            visible: Plugins.panelsFor("PANEL_PLACE_NOW_PLAYING").length > 0
            icon: "extension"
            size: bar.narrow ? 26 : 32
            toggle: true
            checked: Nav.pane === "panels"
            tip: Api.t("plugins")
            onClicked: Nav.togglePane("panels")
        }
        IconButton {
            visible: UiPrefs.values.queue || Nav.paneOpen("queue")
            icon: "queue"
            size: bar.narrow ? 26 : 32
            toggle: true
            checked: Nav.pane === "queue"
            tip: qsTr("Up next")
            onClicked: Nav.togglePane("queue")
        }
        IconButton {
            visible: UiPrefs.values.lyrics || Nav.paneOpen("lyrics")
            icon: "lyrics"
            size: bar.narrow ? 26 : 32
            toggle: true
            checked: Nav.pane === "lyrics"
            tip: Api.t("lyrics")
            onClicked: Nav.togglePane("lyrics")
        }
        IconButton {
            visible: UiPrefs.values.volume
            icon: Store.muted || Store.volume === 0 ? "volume_off" : Store.volume < 0.5 ? "volume_low" : "volume"
            size: bar.narrow ? 26 : 32
            tip: Store.muted ? Api.t("unmute") : Api.t("toggle_mute")
            onClicked: Store.toggleMute()
        }
        Slider {
            visible: UiPrefs.values.volume
            label: Api.t("volume")
            Layout.preferredWidth: bar.narrow ? 52 : 100
            active: Theme.primary
            value: Store.muted ? 0 : Store.volume
            onMoved: value => Store.setVolume(value)
            onCommitted: value => Store.setVolume(value)
        }
        IconButton {
            id: more
            visible: !!Store.track
            icon: "more_horiz"
            size: bar.narrow ? 26 : 32
            tip: qsTr("More")
            onClicked: Nav.menu(Nav.playbackMenu().concat([{ divider: true }], Nav.trackMenu(Store.track)), more, 0, 0)
        }
        IconButton {
            icon: "open_full"
            size: bar.narrow ? 26 : 32
            tip: qsTr("Full screen player")
            onClicked: Nav.nowPlaying = true
        }
    }

    component Link: AppText {
        id: link
        property real size: Theme.font.normal
        signal clicked
        Layout.fillWidth: true
        color: hover.containsMouse ? Theme.m3onSurface : Theme.m3onSurfaceVariant
        font.pixelSize: size
        font.underline: hover.containsMouse
        elide: Text.ElideRight
        MouseArea {
            id: hover
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: link.clicked()
        }
    }
}
