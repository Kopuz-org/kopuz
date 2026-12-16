pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

RowLayout {
    id: info
    property real factor: 1
    property real buttonSize: Theme.spacing.large * 2
    readonly property var song: Store.track
    readonly property bool liked: !!song && Store.isFavorite(song.key)
    readonly property var sourceLink: {
        const context = Store.queueContext
        const playlist = context.playlist?.id
        if (playlist) {
            const name = Store.playlists.find(item => item.id === playlist)?.name || playlist
            return { name, open: () => Nav.open("PlaylistPage", { playlistId: playlist, title: name }) }
        }
        const album = context.album?.id
        if (album) {
            const name = song?.album || album
            return { name, open: () => Nav.openAlbum(album, name) }
        }
        const genre = context.genre?.name
        if (genre) return { name: genre, open: () => Nav.open("GenrePage", { genre }) }
        const artist = context.artistKey
        const credit = artist && song?.credits?.find(item => item.key === artist)
        if (credit) return { name: credit.name, open: () => Nav.openArtist(artist, credit.name) }
        return null
    }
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
        if (song) Nav.menu(Nav.trackMenu(song).concat(Nav.imageMenu(song.artwork)), item, x, y)
    }
    spacing: Theme.spacing.normal * factor

    Item {
        Layout.preferredHeight: UiPrefs.coverSize
        Layout.preferredWidth: UiPrefs.coverSize
        Cover {
            anchors.fill: parent
            visible: !!info.leaving
            artwork: info.leaving?.artwork || null
        }
        Cover {
            anchors.fill: parent
            opacity: info.reveal
            artwork: info.song?.artwork || null
        }
        Rectangle {
            anchors.fill: parent
            radius: Theme.rounding.normal
            color: Theme.alpha(Theme.scrim, 0.55)
            opacity: expand.containsMouse || expand.activeFocus ? 1 : 0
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
            radius: Theme.rounding.normal
            label: Api.t("now_playing")
            disabled: !info.song
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onActivated: Nav.nowPlaying = true
            onMenuRequested: (x, y) => info.menu(expand, x, y)
            onClicked: mouse => { if (mouse.button === Qt.RightButton) info.menu(expand, mouse.x, mouse.y) }
        }
        Tooltip { shown: expand.containsMouse; text: expand.label }
    }

    ColumnLayout {
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        spacing: 0
        Item {
            id: heading
            Layout.fillWidth: true
            implicitHeight: title.implicitHeight
            clip: true
            readonly property real distance: Math.max(0, title.implicitWidth - width)
            readonly property bool walk: distance > 0 && titleLink.containsMouse && Theme.spatial
            AppText {
                width: parent.width
                visible: !!info.leaving
                text: info.leaving?.title || ""
                font: title.font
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
                font.weight: Font.DemiBold
                font.underline: titleLink.containsMouse && !!info.song?.albumId
                elide: Text.ElideRight
                SequentialAnimation on x {
                    running: heading.walk
                    loops: Animation.Infinite
                    onStopped: title.x = 0
                    PauseAnimation { duration: Theme.anim.large * 2 }
                    NumberAnimation { to: -heading.distance; duration: Math.max(Theme.anim.large, heading.distance * 22) }
                    PauseAnimation { duration: Theme.anim.large * 2 }
                    NumberAnimation { to: 0; duration: Math.max(Theme.anim.large, heading.distance * 22) }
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
                onClicked: mouse => { if (mouse.button === Qt.RightButton) info.menu(titleLink, mouse.x, mouse.y) }
            }
            Tooltip { text: title.text; shown: heading.distance > 0 && titleLink.containsMouse }
        }
        Link {
            visible: !!info.song?.artist
            text: info.song?.artist || ""
            onClicked: Nav.openArtistOf(info.song)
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
            color: Theme.readable(Theme.primary, Theme.chrome)
            font.pixelSize: Math.round(Theme.font.small * info.factor)
            elide: Text.ElideRight
        }
    }

    IconButton {
        objectName: "playerFavorite"
        visible: UiPrefs.values.favorite
        disabled: !info.song
        icon: info.liked ? "favorite" : "favorite_border"
        iconColor: info.liked ? Theme.error : Theme.m3onSurfaceVariant
        size: info.buttonSize
        tip: Api.t(info.liked ? "remove_from_favorites" : "add_to_favorites")
        onClicked: Store.setFavorite(info.song.key, !info.liked)
    }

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
            onClicked: mouse => { if (mouse.button === Qt.RightButton) info.menu(hover, mouse.x, mouse.y) }
        }
    }
}
