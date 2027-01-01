pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

Rectangle {
    id: mini
    color: Theme.surfaceContainer
    implicitWidth: 380
    implicitHeight: 148
    readonly property var song: Store.track
    readonly property bool liked: !!song && Store.isFavorite(song.key)
    readonly property real buttonSize: Math.min(Theme.spacing.large * 2, height * 0.28)
    signal expand()

    Rectangle {
        anchors.fill: parent
        visible: UiPrefs.values.backdrop === "palette"
        gradient: Gradient {
            GradientStop { position: 0; color: Theme.primaryContainer }
            GradientStop { position: 1; color: Theme.surfaceContainer }
        }
    }
    Backdrop {
        anchors.fill: parent
        image: UiPrefs.values.backdrop === "artwork" ? Api.art(mini.song?.artwork || null, false) : ""
        blurPixels: Theme.spacing.larger
        darkening: 0.72
    }
    HoverHandler { id: hover }
    DragHandler {
        target: null
        enabled: UiPrefs.values.miniFrameless || Desktop.mac
        onActiveChanged: if (active) mini.Window.window.startSystemMove()
    }
    ColumnLayout {
        anchors.fill: parent
        anchors.leftMargin: Theme.spacing.normal
        anchors.rightMargin: Theme.spacing.normal
        anchors.topMargin: Theme.spacing.smaller
        anchors.bottomMargin: Theme.spacing.small
        spacing: Theme.unit / 2

        RowLayout {
            Layout.fillWidth: true
            LayoutMirroring.enabled: Api.rtl
            LayoutMirroring.childrenInherit: true
            Layout.fillHeight: true
            spacing: Theme.spacing.normal
            Cover {
                Layout.fillHeight: true
                Layout.preferredWidth: height
                artwork: mini.song?.artwork || null
                radius: Theme.rounding.small
            }
            ColumnLayout {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                spacing: 0
                AppText {
                    Layout.fillWidth: true
                    text: mini.song?.title || Api.t("nothing_playing")
                    color: Theme.m3onSurface
                    font.pixelSize: Theme.font.larger
                    font.weight: Theme.weighted(Font.DemiBold, Theme.font.larger)
                    elide: Text.ElideRight
                }
                AppText {
                    Layout.fillWidth: true
                    text: mini.song?.artist || ""
                    color: Theme.m3onSurfaceVariant
                    elide: Text.ElideRight
                }
            }
            IconButton {
                objectName: "restorePlayer"
                Layout.alignment: Qt.AlignTop
                icon: "open_full"
                size: Theme.toolbarButton
                opacity: hover.hovered || focused ? 1 : 0
                Behavior on opacity { NumberAnimation { duration: Theme.anim.small } }
                tip: Commands.tip("view.mini_player", Api.t("restore_full_player"))
                onClicked: mini.expand()
            }
        }
        RowLayout {
            Layout.alignment: Qt.AlignHCenter
            Layout.fillHeight: false
            spacing: Theme.spacing.small
            IconButton {
                objectName: "miniShuffle"
                tip: Commands.tip("player.shuffle", Store.shuffleLabel)
                icon: "shuffle"
                size: mini.buttonSize
                toggle: true
                checked: Store.shuffle
                disabled: !mini.song
                onClicked: Store.toggleShuffle()
            }
            IconButton {
                icon: "previous"
                kind: Theme.material ? "tonal" : "standard"
                size: mini.buttonSize
                tip: Commands.tip("player.previous", Api.t("previous_track"))
                disabled: !mini.song
                onClicked: Store.previous()
            }
            PlayBlob { size: mini.buttonSize; disabled: !mini.song }
            IconButton {
                icon: "next"
                kind: Theme.material ? "tonal" : "standard"
                size: mini.buttonSize
                tip: Commands.tip("player.next", Api.t("next_track"))
                disabled: !mini.song
                onClicked: Store.next()
            }
            IconButton {
                tip: Commands.tip("player.favorite", Api.t(mini.liked ? "remove_from_favorites" : "add_to_favorites"))
                icon: mini.liked ? "favorite" : "favorite_border"
                iconColor: mini.liked ? Theme.error : Theme.m3onSurfaceVariant
                size: mini.buttonSize
                disabled: !mini.song
                onClicked: Store.setFavorite(mini.song.key, !mini.liked)
            }
        }
        SeekRow {
            objectName: "miniSeek"
            Layout.fillHeight: false
            remaining: true
        }
    }
}
