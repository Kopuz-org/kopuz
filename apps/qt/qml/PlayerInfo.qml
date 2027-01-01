pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

RowLayout {
    id: info
    readonly property Item coverSlot: artSlot
    property real factor: 1
    property real buttonSize: Theme.spacing.large * 2
    readonly property var song: Store.track
    readonly property bool liked: !!song && Store.isFavorite(song.key)
    readonly property var sourceLink: Nav.playingFrom(song)
    property var current: null
    property var leaving: null
    property real reveal: 1
    onSongChanged: {
        if (current?.key !== song?.key && current && song && Theme.spatial) {
            leaving = current
            fade.restart()
        }
        current = song
    }
    NumberAnimation {
        id: fade
        target: info
        property: "reveal"
        from: 0
        to: 1
        duration: Theme.anim.normal
        onFinished: info.leaving = null
    }
    function menu(item, x, y) {
        if (song) Nav.menu(Nav.trackMenu(song), item, x, y, item === expand ? artwork : null, Nav.pictureName(song.title, song.artist))
    }
    spacing: Theme.spacing.normal * factor

    Item {
        id: artSlot
        readonly property real coverRadius: Theme.material ? Theme.rounding.small : Theme.rounding.normal
        Layout.preferredHeight: UiPrefs.coverSize
        Layout.preferredWidth: UiPrefs.coverSize
        Cover {
            anchors.fill: parent
            visible: !!info.leaving
            artwork: info.leaving?.artwork || null
            radius: artSlot.coverRadius
        }
        Cover {
            id: artwork
            anchors.fill: parent
            opacity: info.reveal
            artwork: info.song?.artwork || null
            radius: artSlot.coverRadius
        }
        Rectangle {
            anchors.fill: parent
            radius: artSlot.coverRadius
            color: Theme.alpha(Theme.scrim, 0.55)
            opacity: expand.containsMouse || expand.focusVisible ? 1 : 0
            Behavior on opacity { NumberAnimation { duration: Theme.anim.effects } }
            Icon {
                anchors.centerIn: parent
                name: "open_full"
                size: Theme.font.title
                color: Theme.readable(Theme.m3onSurface, Theme.scrim, 18)
            }
        }
        StateLayer {
            id: expand
            objectName: "playerCover"
            radius: artSlot.coverRadius
            label: Api.t("now_playing")
            disabled: !info.song
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onActivated: Nav.nowPlaying = true
            onMenuRequested: (x, y) => info.menu(expand, x, y)
        }
        Tooltip { shown: expand.containsMouse; text: expand.label }
    }

    ColumnLayout {
        id: meta
        Layout.fillWidth: false
        Layout.minimumWidth: 0
        Layout.maximumWidth: Math.max(0, info.width - artSlot.width - (favoriteBtn.visible ? favoriteBtn.width + info.spacing : 0) - info.spacing)
        Layout.preferredWidth: Math.min(implicitWidth, Layout.maximumWidth)
        spacing: 0
        Item {
            id: heading
            Layout.fillWidth: true
            implicitWidth: title.implicitWidth
            implicitHeight: title.implicitHeight
            clip: true
            readonly property real distance: Math.max(0, title.implicitWidth - width)
            // A right-to-left title begins at the right end of its text.
            readonly property real rest: Api.rtl ? -distance : 0
            readonly property bool walk: distance > 0 && titleLink.containsMouse && Theme.spatial
            AppText {
                width: parent.width
                visible: !!info.leaving
                text: info.leaving?.title || ""
                font.pixelSize: title.font.pixelSize
                font.weight: title.font.weight
                color: Theme.m3onSurface
                opacity: 1 - info.reveal
                elide: Text.ElideRight
            }
            AppText {
                id: title
                width: heading.walk ? implicitWidth : heading.width
                text: info.song?.title || Api.t("nothing_playing")
                color: Theme.m3onSurface
                opacity: info.reveal
                font.pixelSize: Math.round(Theme.font.larger * info.factor)
                font.weight: Theme.weighted(Font.DemiBold, Math.round(Theme.font.larger * info.factor))
                font.underline: titleLink.containsMouse && !!info.song?.albumId
                elide: Text.ElideRight
                SequentialAnimation on x {
                    running: heading.walk
                    loops: Animation.Infinite
                    onStopped: title.x = 0
                    PropertyAction { value: heading.rest }
                    PauseAnimation { duration: Theme.anim.large * 2 }
                    NumberAnimation { from: heading.rest; to: Api.rtl ? 0 : -heading.distance; duration: Math.max(Theme.anim.large, heading.distance * 22) }
                    PauseAnimation { duration: Theme.anim.large * 2 }
                    NumberAnimation { to: heading.rest; duration: Math.max(Theme.anim.large, heading.distance * 22) }
                }
            }
            StateLayer {
                id: titleLink
                objectName: "playerTitle"
                label: title.text
                disabled: !info.song
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                onActivated: if (info.song.albumId) Nav.openAlbum(info.song.albumId, info.song.album)
                onMenuRequested: (x, y) => info.menu(titleLink, x, y)
            }
            Tooltip { text: title.text; shown: heading.distance > 0 && titleLink.containsMouse }
        }
        ArtistLinks {
            visible: !!info.song?.artist || !!(info.song?.credits && info.song.credits.length)
            Layout.fillWidth: true
            track: info.song
            color: Theme.m3onSurfaceVariant
            hoverColor: Theme.m3onSurface
            fontSize: Math.round(Theme.font.smaller * info.factor)
            allowContextMenu: true
            allowFallbackSearch: true
            onMenuRequested: (item, x, y) => info.menu(item, x, y)
        }
        Link {
            visible: !!info.song && !!info.sourceLink
            text: Api.t("playing_from") + " " + (info.sourceLink?.name || "")
            onClicked: info.sourceLink.open()
        }
        AppText {
            Layout.fillWidth: true
            visible: UiPrefs.values.quality && !!text
            text: UiPrefs.quality
            color: Theme.primaryText
            font.pixelSize: Math.round(Theme.font.small * info.factor)
            elide: Text.ElideRight
        }
    }

    IconButton {
        id: favoriteBtn
        objectName: "playerFavorite"
        visible: UiPrefs.values.favorite
        disabled: !info.song
        toggle: Theme.material
        checked: info.liked
        icon: info.liked ? "favorite" : "favorite_border"
        iconColor: info.liked ? (Theme.material ? Theme.m3onSecondaryContainer : Theme.error) : Theme.m3onSurfaceVariant
        size: info.buttonSize
        tip: Commands.tip("player.favorite", Api.t(info.liked ? "remove_from_favorites" : "add_to_favorites"))
        onClicked: Store.setFavorite(info.song.key, !info.liked)
    }

    Item { Layout.fillWidth: true }

    component Link: AppText {
        id: link
        signal clicked()
        Layout.fillWidth: true
        color: hover.containsMouse ? Theme.m3onSurface : Theme.m3onSurfaceVariant
        font.pixelSize: Math.round(Theme.font.smaller * info.factor)
        font.underline: hover.containsMouse
        elide: Text.ElideRight
        StateLayer {
            id: hover
            label: link.text
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onActivated: link.clicked()
            onMenuRequested: (x, y) => info.menu(hover, x, y)
        }
    }
}
