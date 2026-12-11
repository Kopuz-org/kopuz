import QtQuick
import QtQuick.Layouts

/// The player docked under the panes, on the window's own container: the song, the transport
/// over a wavy seek bar, and the panes and volume. The Kopuz look sets it apart from the page
/// by a hairline instead.
Item {
    id: bar
    implicitHeight: 92

    Playhead { id: playhead }

    Rectangle {
        visible: !Theme.material
        anchors.fill: parent
        color: Theme.surface
        Rectangle {
            anchors.left: parent.left
            anchors.right: parent.right
            height: 1
            color: Theme.outlineVariant
        }
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 16
        anchors.rightMargin: 18
        spacing: 18

        RowLayout {
            Layout.preferredWidth: 300
            Layout.minimumWidth: 160
            Layout.maximumWidth: 320
            spacing: 14

            Cover {
                Layout.preferredWidth: Theme.material ? 64 : 56
                Layout.preferredHeight: Theme.material ? 64 : 56
                artwork: Store.track ? Store.track.artwork || null : null
                radius: Theme.material ? 12 : 6

                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: Nav.nowPlaying = true
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2

                Text {
                    Layout.fillWidth: true
                    text: Store.track ? Store.track.title : qsTr("Not playing")
                    color: Theme.m3onSurface
                    font.pixelSize: Theme.font.larger
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                }
                Text {
                    Layout.fillWidth: true
                    visible: !!Store.track
                    text: Store.track ? Store.track.artist : ""
                    color: artistArea.containsMouse ? Theme.primary : Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.normal
                    font.underline: artistArea.containsMouse
                    elide: Text.ElideRight
                    MouseArea {
                        id: artistArea
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: Nav.openArtistOf(Store.track)
                    }
                }
            }

            IconButton {
                visible: !!Store.track
                icon: Store.track && Store.isFavorite(Store.track.key) ? "favorite" : "favorite_border"
                iconColor: Store.track && Store.isFavorite(Store.track.key) ? Theme.tertiary : Theme.m3onSurfaceVariant
                size: 36
                tip: qsTr("Favorite")
                onClicked: Store.setFavorite(Store.track.key, !Store.isFavorite(Store.track.key))
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.maximumWidth: 620
            Layout.alignment: Qt.AlignVCenter
            spacing: 0

            RowLayout {
                Layout.alignment: Qt.AlignHCenter
                spacing: 10

                IconButton {
                    icon: "shuffle"
                    size: 36
                    toggle: true
                    checked: Store.shuffle
                    tip: qsTr("Shuffle")
                    disabled: !Store.track
                    onClicked: Store.toggleShuffle()
                }
                IconButton {
                    icon: "previous"
                    size: 40
                    kind: "standard"
                    disabled: !Store.track
                    onClicked: Store.previous()
                }
                PlayBlob {
                    size: Theme.material ? 40 : 36
                    disabled: !Store.track
                }
                IconButton {
                    icon: "next"
                    size: 40
                    kind: "standard"
                    disabled: !Store.track
                    onClicked: Store.next()
                }
                IconButton {
                    icon: Store.loop === "LOOP_MODE_TRACK" ? "repeat_one" : "repeat"
                    size: 36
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
                    text: Api.clock(playhead.shown)
                    color: Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.small
                    font.features: { "tnum": 1 }
                    Layout.preferredWidth: 36
                    horizontalAlignment: Text.AlignRight
                }
                WavySlider {
                    Layout.fillWidth: true
                    hit: 22
                    value: playhead.fraction
                    wavy: Store.playing
                    disabled: !Store.track || Store.durationMs <= 0 || Store.track.seekable === false
                    onMoved: value => playhead.scrub = value * Store.durationMs
                    onCommitted: value => {
                        Store.seek(value * Store.durationMs)
                        playhead.scrub = -1
                    }
                }
                Text {
                    text: Api.clock(Store.durationMs)
                    color: Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.small
                    font.features: { "tnum": 1 }
                    Layout.preferredWidth: 36
                }
            }
        }

        RowLayout {
            Layout.preferredWidth: 280
            Layout.minimumWidth: 150
            Layout.alignment: Qt.AlignRight | Qt.AlignVCenter
            spacing: 4

            Item { Layout.fillWidth: true }

            IconButton {
                id: devices
                visible: !!Store.capabilities.externalDevices && !!Store.activeSource
                icon: "speaker"
                size: 38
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
                size: 38
                toggle: true
                checked: Nav.pane === "panels"
                tip: qsTr("Plugins")
                onClicked: Nav.togglePane("panels")
            }
            IconButton {
                icon: "lyrics"
                size: 38
                toggle: true
                checked: Nav.pane === "lyrics"
                tip: qsTr("Lyrics")
                onClicked: Nav.togglePane("lyrics")
            }
            IconButton {
                icon: "queue"
                size: 38
                toggle: true
                checked: Nav.pane === "queue"
                tip: qsTr("Up next")
                onClicked: Nav.togglePane("queue")
            }
            IconButton {
                icon: Store.muted || Store.volume === 0 ? "volume_off" : Store.volume < 0.5 ? "volume_low" : "volume"
                size: 38
                tip: Store.muted ? qsTr("Unmute") : qsTr("Mute")
                onClicked: Store.toggleMute()
            }
            Slider {
                Layout.preferredWidth: 96
                value: Store.muted ? 0 : Store.volume
                onMoved: value => Store.setVolume(value)
                onCommitted: value => Store.setVolume(value)
            }
        }
    }
}
