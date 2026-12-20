pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

Item {
    id: hero
    required property var album
    property bool editing: false
    property var tracks: []
    readonly property string albumId: album?.id || ""
    readonly property bool liked: tracks.length > 0 && tracks.every(track => Store.isFavorite(track.key))
    readonly property bool compact: width < Theme.font.normal * 34
    readonly property color ink: Theme.readable(Theme.m3onSurface, Theme.scrim, 18)
    readonly property color playFill: Theme.material || Theme.system ? Theme.readable(Theme.primary, Theme.scrim, 3) : ink
    readonly property color playInk: Theme.readable(Theme.material || Theme.system ? Theme.m3onPrimary : Theme.scrim, playFill)
    implicitHeight: grip.pressed ? grip.preview : UiPrefs.values.homeHeroHeight
    Layout.fillWidth: true
    Layout.leftMargin: Theme.spacing.extraLarge
    Layout.rightMargin: Theme.spacing.extraLarge
    onAlbumIdChanged: {
        tracks = []
        const id = albumId
        if (id) Nav.albumTracks(album, items => {
            if (hero && hero.albumId === id) hero.tracks = items
        })
    }

    function toggleAlbum() {
        const target = !liked
        Store.setFavorites(tracks.map(track => track.key), target)
    }
    function menu(x, y, onArtwork = false) {
        if (album) Nav.menu(Nav.albumMenu(album), hero, x, y, onArtwork ? artwork : null, Nav.pictureName(album.title, album.artist))
    }

    PaneCorners {
        radius: GraphicsInfo.api === GraphicsInfo.Software ? Theme.rounding.large : 0
        fill: Theme.surface
    }
    Cover {
        id: artwork
        objectName: "heroCover"
        anchors.fill: parent
        artwork: hero.album?.artwork || null
        source: UiPrefs.values.heroImage ? Api.fileUrl(UiPrefs.values.heroImage) : Api.art(artwork, true)
        hq: true
        radius: Theme.rounding.large
    }
    Rectangle {
        anchors.fill: parent
        radius: Theme.rounding.large
        gradient: Gradient {
            orientation: Gradient.Horizontal
            GradientStop { position: 0; color: Theme.alpha(Theme.scrim, hero.LayoutMirroring.enabled ? 0.2 : 0.95) }
            GradientStop { position: 0.5; color: Theme.alpha(Theme.scrim, 0.95) }
            GradientStop { position: 1; color: Theme.alpha(Theme.scrim, hero.LayoutMirroring.enabled ? 0.95 : 0.2) }
        }
        StateLayer {
            id: area
            label: Api.t("featured_album")
            disabled: !hero.album || hero.editing
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            color: hero.ink
            onActivated: Nav.openAlbum(hero.albumId, hero.album.title)
            onClicked: mouse => { if (mouse.button === Qt.RightButton) hero.menu(mouse.x, mouse.y, true) }
            onMenuRequested: (x, y) => hero.menu(x, y)
        }
    }

    ColumnLayout {
        anchors.left: parent.left
        anchors.leftMargin: hero.compact ? Theme.spacing.larger : Theme.spacing.extraLarge
        anchors.verticalCenter: parent.verticalCenter
        width: hero.width * (hero.compact ? 0.78 : 0.6)
        spacing: Theme.spacing.normal
        AppText {
            id: title
            Layout.fillWidth: true
            text: hero.album?.title || Api.t("featured_album")
            horizontalAlignment: Text.AlignLeft
            color: hero.ink
            font.pixelSize: hero.compact ? Theme.font.headline : Theme.font.display
            font.weight: Font.DemiBold
            maximumLineCount: 2
            wrapMode: Text.Wrap
            elide: Text.ElideRight
            Tooltip { text: title.text; shown: title.truncated && area.containsMouse }
        }
        AppText {
            Layout.fillWidth: true
            visible: !!hero.album?.artist && hero.height > title.implicitHeight + actions.implicitHeight + implicitHeight + Theme.spacing.large * 4
            text: Api.t("by_artist_full", { artist: hero.album?.artist || "" })
            horizontalAlignment: Text.AlignLeft
            color: Theme.alpha(hero.ink, 0.88)
            font.pixelSize: Theme.font.large
            font.weight: Font.Medium
            elide: Text.ElideRight
        }
        RowLayout {
            id: actions
            visible: !!hero.album
            spacing: Theme.spacing.normal
            TextButton {
                objectName: "heroPlay"
                filledColor: hero.playFill
                textColor: hero.playInk
                visible: !hero.compact
                icon: "play"
                text: Api.t("start_listening")
                onClicked: Store.play({ album: { id: hero.albumId } }, 0)
            }
            IconButton {
                objectName: "heroCompactPlay"
                filledColor: hero.playFill
                iconColor: hero.playInk
                visible: hero.compact
                icon: "play"
                kind: "filled"
                tip: Api.t("start_listening")
                onClicked: Store.play({ album: { id: hero.albumId } }, 0)
            }
            IconButton {
                objectName: "heroHeart"
                icon: hero.liked ? "favorite" : "favorite_border"
                disabled: !hero.tracks.length
                iconColor: hero.liked ? Theme.readable(Theme.error, Theme.scrim) : hero.ink
                tip: Api.t(hero.liked ? "remove_from_favorites" : "add_to_favorites")
                onClicked: hero.toggleAlbum()
            }
            IconButton {
                id: more
                icon: "more_horiz"
                iconColor: hero.ink
                tip: Api.t("more_actions_for", { name: title.text })
                onClicked: {
                    const at = more.mapToItem(hero, 0, more.height)
                    hero.menu(at.x, at.y)
                }
            }
        }
    }
    MouseArea {
        id: grip
        objectName: "heroGrip"
        visible: hero.editing && !UiPrefs.locked("homeHeroHeight")
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        height: Theme.spacing.large
        cursorShape: Qt.SizeVerCursor
        property real start
        property real preview: UiPrefs.values.homeHeroHeight
        onPressed: mouse => {
            preview = UiPrefs.values.homeHeroHeight
            start = mapToGlobal(mouse.x, mouse.y).y - preview
        }
        onPositionChanged: mouse => {
            if (pressed)
                preview = UiPrefs.heroHeight(mapToGlobal(mouse.x, mouse.y).y - start)
        }
        onReleased: UiPrefs.set("homeHeroHeight", preview)
        Rectangle {
            anchors.centerIn: parent
            width: Theme.spacing.extraLarge * 2
            height: Theme.unit
            radius: height / 2
            color: grip.pressed ? Theme.primaryIndicator : hero.ink
        }
    }
}
