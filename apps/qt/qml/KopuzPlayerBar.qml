import QtQuick
import QtQuick.Layouts

/// The original Kopuz player bar: the song at the left with where it plays from, the transport
/// over an accent seek bar in the middle, and the panes, volume, more and full screen at the
/// right. A hairline sets it apart from the page.
Rectangle {
    id: bar
    implicitHeight: 96
    color: Theme.surface

    Playhead { id: playhead }

    Rectangle {
        anchors.left: parent.left
        anchors.right: parent.right
        height: 1
        color: Theme.outlineVariant
    }

    Item {
        id: left
        anchors.left: parent.left
        anchors.leftMargin: 14
        anchors.verticalCenter: parent.verticalCenter
        width: Math.min(320, bar.width * 0.28)
        height: 72

        RowLayout {
            anchors.fill: parent
            spacing: 14

            Cover {
                Layout.preferredWidth: 72
                Layout.preferredHeight: 72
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
                Text {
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
                    visible: !!Store.track && !!Store.track.album
                    text: Store.track ? qsTr("Playing from %1").arg(Store.track.album) : ""
                    size: Theme.font.small - 1
                    faint: true
                    onClicked: Nav.openAlbum(Store.track.albumId, Store.track.album)
                }
            }

            IconButton {
                visible: !!Store.track
                icon: Store.track && Store.isFavorite(Store.track.key) ? "favorite" : "favorite_border"
                iconColor: Store.track && Store.isFavorite(Store.track.key) ? Theme.primary : Theme.m3onSurfaceVariant
                size: 32
                tip: qsTr("Favorite")
                onClicked: Store.setFavorite(Store.track.key, !Store.isFavorite(Store.track.key))
            }
        }
    }

    ColumnLayout {
        anchors.centerIn: parent
        width: Math.min(560, bar.width - left.width * 2 - 40)
        spacing: 6

        RowLayout {
            Layout.alignment: Qt.AlignHCenter
            spacing: 14
            IconButton {
                icon: "shuffle"
                size: 32
                toggle: true
                checked: Store.shuffle
                tip: qsTr("Shuffle")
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
                tip: Store.playing ? qsTr("Pause") : qsTr("Play")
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
                icon: Store.loop === "LOOP_MODE_TRACK" ? "repeat_one" : "repeat"
                size: 32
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
            Text {
                Layout.preferredWidth: 36
                horizontalAlignment: Text.AlignRight
                text: Api.clock(playhead.shown)
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.small
                font.features: { "tnum": 1 }
            }
            WavySlider {
                Layout.fillWidth: true
                active: Theme.primary
                disabled: !Store.track || Store.durationMs <= 0 || Store.track.seekable === false
                value: playhead.fraction
                onMoved: value => playhead.scrub = value * Store.durationMs
                onCommitted: value => {
                    Store.seek(value * Store.durationMs)
                    playhead.scrub = -1
                }
            }
            Text {
                Layout.preferredWidth: 36
                text: Api.clock(Store.durationMs)
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.small
                font.features: { "tnum": 1 }
            }
        }
    }

    RowLayout {
        anchors.right: parent.right
        anchors.rightMargin: 16
        anchors.verticalCenter: parent.verticalCenter
        spacing: 6

        IconButton {
            id: devices
            visible: !!Store.capabilities.externalDevices && !!Store.activeSource
            icon: "speaker"
            size: 32
            tip: qsTr("Play on")
            onClicked: Api.call("GetExternalDevices", { sourceId: Store.activeSource.id }, reply => {
                const list = reply.devices || []
                const pick = id => Api.call("SelectExternalDevice", id ? { sourceId: Store.activeSource.id, deviceId: id } : { sourceId: Store.activeSource.id })
                Nav.menu([{ label: qsTr("This computer"), icon: "speaker", checked: !list.some(device => device.active), action: () => pick(null) }]
                    .concat(list.length > 0 ? [{ divider: true }] : [])
                    .concat(list.map(device => ({ label: device.name, icon: Api.glyph(device.icon, "speaker"), checked: device.active, action: () => pick(device.id) }))),
                    devices, 0, -8 - Math.min(10, list.length + 2) * 42)
            })
        }
        IconButton {
            visible: Plugins.panelsFor("PANEL_PLACE_NOW_PLAYING").length > 0
            icon: "extension"
            size: 32
            toggle: true
            checked: Nav.pane === "panels"
            tip: qsTr("Plugins")
            onClicked: Nav.togglePane("panels")
        }
        IconButton {
            icon: "queue"
            size: 32
            toggle: true
            checked: Nav.pane === "queue"
            tip: qsTr("Up next")
            onClicked: Nav.togglePane("queue")
        }
        IconButton {
            icon: "lyrics"
            size: 32
            toggle: true
            checked: Nav.pane === "lyrics"
            tip: qsTr("Lyrics")
            onClicked: Nav.togglePane("lyrics")
        }
        IconButton {
            icon: Store.muted || Store.volume === 0 ? "volume_off" : Store.volume < 0.5 ? "volume_low" : "volume"
            size: 32
            tip: Store.muted ? qsTr("Unmute") : qsTr("Mute")
            onClicked: Store.toggleMute()
        }
        Slider {
            Layout.preferredWidth: 100
            active: Theme.primary
            value: Store.muted ? 0 : Store.volume
            onMoved: value => Store.setVolume(value)
            onCommitted: value => Store.setVolume(value)
        }
        IconButton {
            id: more
            visible: !!Store.track
            icon: "more_horiz"
            size: 32
            tip: qsTr("More")
            onClicked: Nav.menu(Nav.trackMenu(Store.track), more, 0, -8 - Nav.trackMenu(Store.track).length * 40)
        }
        IconButton {
            icon: "open_full"
            size: 32
            tip: qsTr("Full screen player")
            onClicked: Nav.nowPlaying = true
        }
    }

    /// Words that open something when clicked, brightening and underlining under the pointer.
    component Link: Text {
        id: link
        property real size: Theme.font.normal
        property bool faint: false
        signal clicked
        Layout.fillWidth: true
        color: hover.containsMouse ? Theme.m3onSurface : faint ? Theme.alpha(Theme.m3onSurfaceVariant, 0.8) : Theme.m3onSurfaceVariant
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
