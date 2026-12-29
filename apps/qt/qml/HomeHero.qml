pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Kopuz

Item {
    id: hero
    clip: true
    required property var album
    property bool editing: false
    property var tracks: []
    readonly property string albumId: album?.id || ""
    readonly property bool liked: tracks.length > 0 && tracks.every(track => Store.isFavorite(track.key))
    readonly property bool compact: width < Theme.font.normal * 34
    readonly property real inset: Math.min(height / 10, compact ? Theme.spacing.normal : Theme.spacing.extraLarge)
    readonly property real artSize: Math.max(0, Math.min(height - 2 * inset, width * 0.34))
    readonly property var sources: {
        const choices = []
        const path = UiPrefs.values.heroImage
        if (path) choices.push({ url: Api.fileUrl(path), path })
        const albumArt = album?.artwork
        const trackArt = tracks.find(track => track.artwork?.target)?.artwork
        for (const ref of [albumArt, trackArt]) {
            if (!ref?.target) continue
            for (const hq of [true, false]) {
                const url = Api.art(ref, hq)
                if (url && !choices.some(item => item.url === url)) choices.push({ url, ref })
            }
        }
        return choices
    }
    property int attempt: 0
    onSourcesChanged: attempt = 0
    readonly property var image: sources[attempt]
    property int request: 0
    property string seed: ""
    function updateTint() {
        seed = ""
        request = 0
        const current = image
        if (current?.path) {
            request = --Api.heroSeedRequest
            Daemon.imageSeed(current.path, request)
        } else if (current?.ref) {
            Api.palette(current.ref, palette => {
                if (hero && hero.image?.url === current.url) hero.seed = palette?.source || ""
            })
        }
    }
    Connections {
        target: Daemon
        function onImageSeedRead(request, value) {
            if (request && request === hero.request) hero.seed = value
        }
    }
    readonly property bool tinted: Theme.accentMode !== "off" || Theme.ambient !== "off"
    readonly property color tint: {
        const color = seed ? Qt.color(seed) : Theme.primary
        const l = Math.max(0.45, Math.min(0.55, color.hslLightness))
        if (Math.abs(color.hslLightness - l) < 0.001) return color
        return Qt.hsla(Math.max(0, color.hslHue), color.hslSaturation, l, 1)
    }
    readonly property color leadingGround: tinted ? Theme.mix(Theme.scrim, tint, 0.55) : Theme.surfaceContainerLow
    readonly property color ground: tinted ? Theme.mix(Theme.scrim, tint, 0.36) : Theme.surfaceContainerLow
    readonly property color ink: Theme.readable(Theme.material
        && Theme.contrast(Theme.inverseOnSurface, ground) > Theme.contrast(Theme.m3onSurface, ground)
        ? Theme.inverseOnSurface : Theme.m3onSurface, ground, 7)
    readonly property color playFill: Theme.readable(tinted ? tint : Theme.primary, ground, 4.5)
    readonly property color playInk: Theme.readable(tinted ? Theme.scrim : Theme.m3onPrimary, playFill)
    implicitHeight: grip.pressed ? grip.preview : UiPrefs.values.homeHeroHeight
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
        if (album) Nav.menu(Nav.albumMenu(album), hero, x, y, onArtwork ? cover : null, Nav.pictureName(album.title, album.artist))
    }

    readonly property real heroRadius: Theme.material ? Theme.rounding.extraLarge : Theme.rounding.large
    PaneCorners {
        radius: GraphicsInfo.api === GraphicsInfo.Software ? hero.heroRadius : 0
        fill: Theme.surface
    }
    Rectangle {
        anchors.fill: parent
        radius: hero.heroRadius
        color: hero.ground
        border.width: !hero.tinted && !Theme.material ? 1 : 0
        border.color: Theme.outlineVariant
        Rectangle {
            objectName: "heroTint"
            anchors.fill: parent
            visible: hero.tinted
            radius: parent.radius
            gradient: Gradient {
                orientation: Gradient.Horizontal
                GradientStop { position: 0; color: hero.leadingGround }
                GradientStop { position: 0.35; color: hero.ground }
                GradientStop { position: 1; color: Theme.mix(Theme.scrim, hero.tint, 0.22) }
            }
        }
        Cover {
            id: cover
            objectName: "heroCover"
            anchors.left: parent.left
            anchors.leftMargin: hero.inset
            anchors.verticalCenter: parent.verticalCenter
            width: hero.artSize
            height: width
            radius: Theme.material ? Theme.rounding.large : Theme.rounding.normal
            clipSoftware: true
            artwork: hero.image?.ref || null
            source: hero.image?.url || ""
            onSourceChanged: Qt.callLater(hero.updateTint)
            onFailedChanged: if (failed && hero.attempt + 1 < hero.sources.length) ++hero.attempt
        }
        StateLayer {
            id: area
            label: Api.t("featured_album")
            disabled: !hero.album || hero.editing
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            color: hero.ink
            onActivated: Nav.openAlbum(hero.albumId, hero.album.title)
            onMenuRequested: (x, y) => hero.menu(x, y, true)
        }
    }

    ColumnLayout {
        anchors.left: parent.left
        anchors.leftMargin: hero.artSize + 2 * hero.inset
        anchors.right: parent.right
        anchors.rightMargin: hero.inset
        anchors.verticalCenter: parent.verticalCenter
        spacing: Theme.spacing.normal
        AppText {
            id: title
            objectName: "heroTitle"
            Layout.fillWidth: true
            text: hero.album?.title || Api.t("featured_album")
            horizontalAlignment: Text.AlignLeft
            color: hero.ink
            font.pixelSize: hero.compact ? Theme.font.headline : Theme.font.display
            font.weight: Theme.weighted(Font.DemiBold, hero.compact ? Theme.font.headline : Theme.font.display)
            maximumLineCount: hero.height < 210 ? 1 : 2
            wrapMode: Text.Wrap
            elide: Text.ElideRight
            Tooltip { text: title.text; shown: title.truncated && area.containsMouse }
        }
        AppText {
            Layout.fillWidth: true
            visible: !!hero.album?.artist && hero.height > title.height + actions.implicitHeight + implicitHeight + Theme.spacing.large * 4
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
                kind: Theme.material ? "tonal" : "standard"
                icon: hero.liked ? "favorite" : "favorite_border"
                disabled: !hero.tracks.length
                iconColor: hero.liked ? Theme.readable(Theme.error, Theme.material ? Theme.secondaryContainer : hero.ground)
                    : (Theme.material ? Theme.m3onSecondaryContainer : hero.ink)
                tip: Api.t(hero.liked ? "remove_from_favorites" : "add_to_favorites")
                onClicked: hero.toggleAlbum()
            }
            IconButton {
                id: more
                kind: Theme.material ? "tonal" : "standard"
                icon: "more_horiz"
                iconColor: Theme.material ? Theme.m3onSecondaryContainer : hero.ink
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
