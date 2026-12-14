import QtQuick
import QtQuick.Layouts

Item {
    id: bar
    implicitHeight: UiPrefs.barHeight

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
                Layout.preferredWidth: UiPrefs.coverSize
                Layout.preferredHeight: UiPrefs.coverSize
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

                AppText {
                    Layout.fillWidth: true
                    text: Store.track ? Store.track.title : qsTr("Not playing")
                    color: Theme.m3onSurface
                    font.pixelSize: Theme.font.larger
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                }
                AppText {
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
                iconColor: Store.track && Store.isFavorite(Store.track.key) ? Theme.tertiary : Theme.m3onSurfaceVariant
                size: 36
                tip: qsTr("Favorite")
                onClicked: Store.setFavorite(Store.track.key, !Store.isFavorite(Store.track.key))
            }
        }

        Item {
            Layout.fillWidth: true
            Layout.minimumWidth: 260
            Layout.fillHeight: true

            ColumnLayout {
                anchors.centerIn: parent
                width: Math.min(620, parent.width)
                spacing: 0

                RowLayout {
                    Layout.alignment: Qt.AlignHCenter
                    spacing: Theme.material ? 3 : 10

                    IconButton {
                        visible: UiPrefs.values.shuffle
                        connected: Theme.material
                        first: true
                        icon: "shuffle"
                        size: Theme.material ? 40 : 36
                        toggle: true
                        checked: Store.shuffle
                        tip: Api.t("shuffle")
                        disabled: !Store.track
                        onClicked: Store.toggleShuffle()
                    }
                    IconButton {
                        tip: qsTr("Previous")
                        connected: Theme.material
                        first: !UiPrefs.values.shuffle
                        last: true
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
                        tip: qsTr("Next")
                        connected: Theme.material
                        first: true
                        last: !UiPrefs.values.repeat
                        icon: "next"
                        size: 40
                        kind: "standard"
                        disabled: !Store.track
                        onClicked: Store.next()
                    }
                    IconButton {
                        visible: UiPrefs.values.repeat
                        connected: Theme.material
                        last: true
                        icon: Store.loop === "LOOP_MODE_TRACK" ? "repeat_one" : "repeat"
                        size: Theme.material ? 40 : 36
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
                        text: Api.clock(playhead.shown)
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.small
                        font.features: { "tnum": 1 }
                        Layout.preferredWidth: 36
                        horizontalAlignment: Text.AlignRight
                    }
                    WavySlider {
                        label: Api.t("seek_position")
                        Layout.fillWidth: true
                        hit: 22
                        value: playhead.fraction
                        wavy: Store.playing
                        disabled: !Store.track || Store.durationMs <= 0 || Store.track.seekable === false
                        onMoved: value => playhead.scrub = value * Store.durationMs
                        onCommitted: value => {
                            Store.seek(value * Store.durationMs)
                            playhead.release()
                        }
                        onCanceled: playhead.release()
                    }
                    AppText {
                        text: Api.clock(Store.durationMs)
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.small
                        font.features: { "tnum": 1 }
                        Layout.preferredWidth: 36
                    }
                }
            }
        }

        RowLayout {
            Layout.preferredWidth: 308
            Layout.maximumWidth: 360
            Layout.minimumWidth: 180
            Layout.alignment: Qt.AlignRight | Qt.AlignVCenter
            spacing: 4

            Item { Layout.fillWidth: true }

            IconButton {
                id: devices
                visible: !!Store.capabilities.externalDevices && !!Store.activeSource
                icon: "speaker"
                size: 38
                tip: Api.t("external_play_on")
                onClicked: Api.call("GetExternalDevices", { sourceId: Store.activeSource.id }, reply => {
                    const list = reply.devices || []
                    const pick = id => Api.call("SelectExternalDevice", id ? { sourceId: Store.activeSource.id, deviceId: id } : { sourceId: Store.activeSource.id })
                    Nav.menu([{ label: qsTr("This computer"), icon: "speaker", checked: !list.some(device => device.active), action: () => pick(null) }]
                        .concat(list.length > 0 ? [{ divider: true }] : [])
                        .concat(list.map(device => ({ label: device.name, icon: Api.glyph(device.icon, "speaker"), checked: device.active, action: () => pick(device.id) }))),
                        devices, 0, devices.height + 4)
                })
            }
            IconButton {
                visible: Plugins.panelsFor("PANEL_PLACE_NOW_PLAYING").length > 0
                icon: "extension"
                size: 38
                toggle: true
                checked: Nav.pane === "panels"
                tip: Api.t("plugins")
                onClicked: Nav.togglePane("panels")
            }
            IconButton {
                visible: UiPrefs.values.lyrics
                connected: Theme.material && UiPrefs.values.queue
                first: true
                icon: "lyrics"
                size: 38
                toggle: true
                checked: Nav.paneOpen("lyrics")
                tip: Api.t("lyrics")
                onClicked: Nav.togglePane("lyrics")
            }
            IconButton {
                visible: UiPrefs.values.queue
                connected: Theme.material && UiPrefs.values.lyrics
                last: true
                icon: "queue"
                size: 38
                toggle: true
                checked: Nav.paneOpen("queue")
                tip: qsTr("Up next")
                onClicked: Nav.togglePane("queue")
            }
            IconButton {
                id: extras
                visible: !!Store.track
                icon: "more"
                size: 38
                tip: qsTr("More")
                onClicked: Nav.menu(Nav.playbackMenu().concat([{ divider: true }], Nav.trackMenu(Store.track)), extras, 0, 0)
            }
            IconButton {
                visible: UiPrefs.values.volume
                icon: Store.muted || Store.volume === 0 ? "volume_off" : Store.volume < 0.5 ? "volume_low" : "volume"
                size: 38
                tip: Store.muted ? Api.t("unmute") : Api.t("toggle_mute")
                onClicked: Store.toggleMute()
            }
            Slider {
                label: Api.t("volume")
                visible: UiPrefs.values.volume
                Layout.preferredWidth: Math.max(50, Math.min(96, bar.width / 12))
                value: Store.muted ? 0 : Store.volume
                onMoved: value => Store.setVolume(value)
                onCommitted: value => Store.setVolume(value)
            }
        }
    }
}
