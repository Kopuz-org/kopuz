import QtQuick
import QtQuick.Layouts
import QtQuick.Effects

Rectangle {
    id: player
    property var stageWindow: null
    color: Theme.surface

    MouseArea {
        anchors.fill: parent
        enabled: Nav.nowPlaying || !!player.stageWindow
        hoverEnabled: true
        acceptedButtons: Qt.AllButtons
        preventStealing: true
        onWheel: wheel => wheel.accepted = true
    }

    Playhead { id: playhead }

    readonly property string preferredTab: UiPrefs.values.sheetTab
    property string side: preferredTab
    onSideChanged: if (side && side !== preferredTab && !stageWindow) UiPrefs.set("sheetTab", side)
    onPreferredTabChanged: if (side) side = preferredTab
    Connections {
        target: Nav
        function onSheetRequested(name) { player.side = player.side === name ? "" : name }
    }
    readonly property bool useBar: !!Store.config.fullscreenUsePlayerBar
    readonly property real artLimit: ({ small: 260, medium: 380, large: 520, xl: 740 })[UiPrefs.values.heroSize] || Infinity
    readonly property real zoom: Store.nowPlayingScale * Math.max(1, Math.min(1.4, height / 900))

    Shortcut { sequence: "Ctrl+="; enabled: player.visible; onActivated: Store.setNowPlayingScale(Store.nowPlayingScale + 0.1) }
    Shortcut { sequence: "Ctrl++"; enabled: player.visible; onActivated: Store.setNowPlayingScale(Store.nowPlayingScale + 0.1) }
    Shortcut { sequence: "Ctrl+-"; enabled: player.visible; onActivated: Store.setNowPlayingScale(Store.nowPlayingScale - 0.1) }
    Shortcut { sequence: "Ctrl+0"; enabled: player.visible; onActivated: Store.setNowPlayingScale(1) }

    Rectangle {
        anchors.fill: parent
        visible: UiPrefs.values.backdrop === "palette"
        gradient: Gradient {
            GradientStop { position: 0; color: Theme.primaryContainer }
            GradientStop { position: 1; color: Theme.surface }
        }
    }

    Item {
        visible: UiPrefs.values.backdrop === "artwork"
        anchors.fill: parent
        clip: true
        Item {
            id: blurred
            readonly property real span: Math.max(player.width, player.height) * 1.2
            width: 80
            height: 80
            anchors.centerIn: parent
            scale: span / width
            Image {
                id: wash
                anchors.fill: parent
                source: Api.art(Store.track ? Store.track.artwork || null : null, false)
                sourceSize: Qt.size(80, 80)
                fillMode: Image.PreserveAspectCrop
                asynchronous: true
                visible: false
            }
            MultiEffect {
                anchors.fill: parent
                source: wash
                autoPaddingEnabled: false
                blurEnabled: true
                blur: 1
                blurMax: 32
                blurMultiplier: 1
                saturation: 0.25
                brightness: -0.2
                opacity: 0.85
            }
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
        tip: Api.t("close")
        onClicked: player.stageWindow ? player.stageWindow.close() : Nav.nowPlaying = false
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
            checked: player.side === "lyrics"
            tip: Api.t("lyrics")
            onClicked: player.side = player.side === "lyrics" ? "" : "lyrics"
        }
        IconButton {
            icon: "queue"
            size: 44
            toggle: true
            checked: player.side === "queue"
            tip: qsTr("Up next")
            onClicked: {
                player.side = player.side === "queue" ? "" : "queue"
            }
        }
    }

    RowLayout {
        anchors.fill: parent
        anchors.margins: 40
        anchors.topMargin: 84
        anchors.bottomMargin: 24
        layoutDirection: UiPrefs.values.sheetSide === "left" ? Qt.RightToLeft : Qt.LeftToRight
        spacing: 56

        ColumnLayout {
            id: column
            visible: player.side === "" || player.width > 900
            Layout.fillHeight: true
            Layout.fillWidth: !pane.visible
            Layout.preferredWidth: pane.visible ? Math.min(player.width * 0.5, Math.max(440, player.width * 0.3) * player.zoom) : -1
            Layout.maximumWidth: Math.max(640, player.width * 0.55)
            Layout.alignment: Qt.AlignHCenter
            spacing: 18

            Item {
                id: room
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.minimumHeight: 120

                Loader {
                    anchors.centerIn: parent
                    width: room.width
                    height: Math.min(room.height, room.width * 9 / 16)
                    active: Store.trackVersion === "TRACK_VERSION_VIDEO" && player.visible
                    sourceComponent: MusicVideo { key: Store.track ? Store.track.key : "" }
                }

                Cover {
                    id: art
                    visible: Store.trackVersion !== "TRACK_VERSION_VIDEO"
                    anchors.centerIn: parent
                    width: Math.min(room.width, room.height, player.artLimit)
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

            Segmented {
                Layout.alignment: Qt.AlignHCenter
                visible: Store.trackVersion !== ""
                options: [
                    { value: "TRACK_VERSION_SONG", label: Api.t("track_version_song") },
                    { value: "TRACK_VERSION_VIDEO", label: Api.t("track_version_video") }
                ]
                value: Store.trackVersion
                onChosen: value => {
                    if (value !== Store.trackVersion)
                        Store.setVersion(value)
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
                        AppText {
                            Layout.fillWidth: true
                            text: Store.track ? Store.track.title : ""
                            color: Theme.m3onSurface
                            font.pixelSize: Math.round(Theme.font.headline * player.zoom)
                            font.weight: Font.Bold
                            elide: Text.ElideRight
                        }
                        AppText {
                            Layout.fillWidth: true
                            text: Store.track ? Store.track.artist : ""
                            color: Theme.m3onSurfaceVariant
                            font.pixelSize: Math.round(Theme.font.large * player.zoom)
                            elide: Text.ElideRight
                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: Nav.openArtistOf(Store.track)
                            }
                        }
                    }
                    IconButton {
                        tip: Store.track && Store.isFavorite(Store.track.key) ? Api.t("remove_from_favorites") : Api.t("add_to_favorites")
                        visible: !!Store.track && !player.useBar
                        icon: Store.track && Store.isFavorite(Store.track.key) ? "favorite" : "favorite_border"
                        iconColor: Store.track && Store.isFavorite(Store.track.key) ? Theme.tertiary : Theme.m3onSurfaceVariant
                        size: 48
                        onClicked: Store.setFavorite(Store.track.key, !Store.isFavorite(Store.track.key))
                    }
                }

                AppText {
                    Layout.fillWidth: true
                    visible: UiPrefs.values.quality && !!text
                    text: UiPrefs.quality
                    font.pixelSize: Theme.font.normal
                    color: Theme.m3onSurfaceVariant
                    elide: Text.ElideRight
                }
                WavySlider {
                    label: Api.t("seek_position")
                    visible: !player.useBar
                    Layout.fillWidth: true
                    Layout.topMargin: 10
                    hit: 33.6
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
                RowLayout {
                    visible: !player.useBar
                    Layout.fillWidth: true
                    AppText {
                        text: Api.clock(playhead.shown)
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.smaller
                        font.features: { "tnum": 1 }
                    }
                    Item { Layout.fillWidth: true }
                    AppText {
                        text: "-" + Api.clock(Math.max(0, Store.durationMs - playhead.shown))
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.smaller
                        font.features: { "tnum": 1 }
                    }
                }
            }

            RowLayout {
                Layout.alignment: Qt.AlignHCenter
                visible: !player.useBar
                Layout.bottomMargin: 8
                spacing: 16
                IconButton {
                    tip: Api.t("shuffle")
                    icon: "shuffle"
                    size: 44
                    toggle: true
                    checked: Store.shuffle
                    onClicked: Store.toggleShuffle()
                }
                IconButton {
                    tip: qsTr("Previous")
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
                    tip: qsTr("Next")
                    icon: "next"
                    kind: "tonal"
                    size: 56
                    onClicked: Store.next()
                }
                IconButton {
                    tip: qsTr("Repeat")
                    icon: Store.loop === "LOOP_MODE_TRACK" ? "repeat_one" : "repeat"
                    size: 44
                    toggle: true
                    checked: Store.loop !== "LOOP_MODE_NONE"
                    onClicked: Store.cycleLoop()
                }
            }
        }

        Item {
            id: pane
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: player.side !== ""

            LyricsView {
                anchors.fill: parent
                visible: player.side === "lyrics"
                fontSize: Math.round(Theme.font.headline * player.zoom)
            }
            Rectangle {
                anchors.fill: parent
                visible: player.side === "queue"
                radius: Theme.rounding.extraLarge
                color: Theme.alpha(Theme.surfaceContainer, 0.7)
                RoundedMask {
                    id: queueMask
                    radius: parent.radius
                }
                Loader {
                    anchors.fill: parent
                    active: player.side === "queue"
                    layer.enabled: active
                    layer.effect: MultiEffect {
                        maskEnabled: true
                        maskSource: queueMask
                    }
                    sourceComponent: QueuePane { onCloseRequested: player.side = "" }
                }
            }
        }
    }
}
