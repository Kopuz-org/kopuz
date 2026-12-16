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

    Backdrop {
        anchors.fill: parent
        image: Api.art(mini.song?.artwork || null, false)
        blurPixels: Theme.spacing.larger
        darkening: 0.72
    }
    HoverHandler { id: hover }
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
                Layout.preferredHeight: parent.height
                Layout.preferredWidth: parent.height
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
                    font.weight: Font.DemiBold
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
                id: restore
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
                size: mini.buttonSize
                tip: Commands.tip("player.previous", Api.t("previous_track"))
                disabled: !mini.song
                onClicked: Store.previous()
            }
            PlayBlob { size: mini.buttonSize; disabled: !mini.song }
            IconButton {
                icon: "next"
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
    MouseArea {
        width: parent.width
        height: 10
        visible: UiPrefs.values.miniFrameless
        cursorShape: Qt.SizeAllCursor
        onPressed: mini.Window.window.startSystemMove()
    }
}
