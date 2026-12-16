import QtQuick
import QtQuick.Window
import QtQuick.Layouts

Window {
    id: mini
    width: 380
    height: 132
    minimumWidth: 300
    minimumHeight: 112
    maximumHeight: 180
    flags: Qt.Window | Qt.WindowStaysOnTopHint | (UiPrefs.values.miniFrameless ? Qt.FramelessWindowHint : 0)
    color: Theme.surfaceContainer
    title: Store.track ? Store.track.title + " · " + Store.track.artist : "Kopuz"

    signal expand
    Shortcut { sequence: "Escape"; enabled: mini.visible; onActivated: mini.expand() }

    onClosing: close => {
        close.accepted = false
        mini.expand()
    }

    MouseArea {
        width: parent.width
        height: 12
        z: 1
        visible: UiPrefs.values.miniFrameless
        cursorShape: Qt.SizeAllCursor
        onPressed: mini.startSystemMove()
    }

    Playhead { id: playhead }

    Rectangle {
        anchors.fill: parent
        gradient: Gradient {
            GradientStop { position: 0; color: Theme.alpha(Theme.primary, 0.14) }
            GradientStop { position: 1; color: "transparent" }
        }
    }

    RowLayout {
        anchors.fill: parent
        anchors.margins: 12
        spacing: 12

        Cover {
            Layout.preferredWidth: mini.height - 24
            Layout.preferredHeight: mini.height - 24
            artwork: Store.track ? Store.track.artwork || null : null
            radius: Theme.rounding.small
        }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 2

            RowLayout {
                Layout.fillWidth: true
                spacing: 4
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 0
                    AppText {
                        Layout.fillWidth: true
                        text: Store.track ? Store.track.title : qsTr("Nothing playing")
                        color: Theme.m3onSurface
                        font.pixelSize: Theme.font.larger
                        font.weight: Font.DemiBold
                        elide: Text.ElideRight
                    }
                    AppText {
                        Layout.fillWidth: true
                        text: Store.track ? Store.track.artist : ""
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.normal
                        elide: Text.ElideRight
                    }
                }
                IconButton {
                    icon: "open_full"
                    size: 30
                    tip: qsTr("Back to the full window")
                    onClicked: mini.expand()
                }
            }

            Item { Layout.fillHeight: true }

            RowLayout {
                Layout.alignment: Qt.AlignHCenter
                spacing: 4
                IconButton {
                    tip: Store.track && Store.isFavorite(Store.track.key) ? Api.t("remove_from_favorites") : Api.t("add_to_favorites")
                    icon: Store.track && Store.isFavorite(Store.track.key) ? "favorite" : "favorite_border"
                    size: 32
                    disabled: !Store.track
                    onClicked: Store.setFavorite(Store.track.key, !Store.isFavorite(Store.track.key))
                }
                IconButton { icon: "previous"; size: 36; onClicked: Store.previous() }
                IconButton {
                    tip: Store.playing ? Api.t("pause") : Api.t("play")
                    icon: Store.playing ? "pause" : "play"
                    kind: "filled"
                    size: 40
                    disabled: !Store.track
                    onClicked: Store.toggle()
                }
                IconButton { icon: "next"; size: 36; onClicked: Store.next() }
                IconButton {
                    tip: qsTr("Repeat")
                    icon: Store.loop === "LOOP_MODE_TRACK" ? "repeat_one" : "repeat"
                    size: 32
                    toggle: true
                    checked: Store.loop !== "LOOP_MODE_NONE"
                    onClicked: Store.cycleLoop()
                }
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
        }
    }
}
