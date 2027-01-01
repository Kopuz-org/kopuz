pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

Rectangle {
    id: player
    LayoutMirroring.enabled: Api.rtl
    LayoutMirroring.childrenInherit: true
    property var stageWindow: null
    property real leadingInset: 0
    // Set while the sheet covers the window's own header.
    property var host: null
    property Item flightLayer: null
    property Item barCover: null
    property real progress: 1
    readonly property bool flying: Theme.spatial && progress > 0 && progress < 1 && !!song
        && !!flightLayer && !!barCover && barCover.width > 0 && art.visible && art.width > 0
    Binding {
        target: player.barCover
        property: "opacity"
        when: player.flying
        value: 0
    }
    color: Theme.surface
    readonly property var song: Store.track
    readonly property bool liked: !!song && Store.isFavorite(song.key)
    readonly property var origin: Nav.playingFrom(song)
    readonly property bool useBar: !stageWindow && !!Store.config.fullscreenUsePlayerBar
    readonly property bool onLeft: (UiPrefs.values.sheetSide === "left") !== Api.rtl
    readonly property bool stacked: height > width * 1.2
    readonly property bool folded: UiPrefs.values.sheetFolded
    readonly property string side: UiPrefs.values.sheetTab === "panels" && !panel.pluginTabs.length ? "queue" : UiPrefs.values.sheetTab
    readonly property real artLimit: ({ small: 260, medium: 380, large: 520, xl: 740 })[UiPrefs.values.heroSize] || Infinity
    readonly property real zoom: Store.nowPlayingScale * Math.max(1, Math.min(1.4, height / 900))
    readonly property real inset: Math.min(Theme.spacing.large, width / 40)
    readonly property real titlebarHeight: 2 * closeButton.y + closeButton.height
    readonly property bool tight: column.height < Theme.font.normal * 43
    readonly property real buttonSize: tight ? Theme.toolbarButton : Theme.spacing.large * 2
    readonly property bool showVisualizer: UiPrefs.values.visualizer !== "off"
        && UiPrefs.values.motion !== "off"
        && (UiPrefs.values.visualizerPlace === "now_playing" || UiPrefs.values.visualizerPlace === "both")
        && Store.trackVersion !== "TRACK_VERSION_VIDEO"
    readonly property bool radialVisualizer: showVisualizer && UiPrefs.values.visualizer === "radial"
    readonly property string stats: UiPrefs.values.quality ? UiPrefs.quality
        : song?.bitrate ? Api.t("bitrate_kbps", { kbps: song.bitrate }) : ""
    // The blurred cover shows through its wash, so read against the brightest or darkest it can get.
    readonly property real darkening: 0.68
    readonly property color subtle: Theme.readable(Theme.m3onSurfaceVariant,
        UiPrefs.values.backdrop === "artwork" ? Theme.mix(Theme.surface.hslLightness < 0.5 ? "white" : "black", Theme.surface, darkening)
            : UiPrefs.values.backdrop === "palette" ? Theme.primaryContainer : Theme.surface)
    property var current: null
    property var leaving: null
    property real reveal: 1

    onSongChanged: {
        if (current && song && current.key !== song.key && Theme.spatial) {
            leaving = current
            fade.restart()
        }
        current = song
    }
    NumberAnimation {
        id: fade
        target: player
        property: "reveal"
        from: 0
        to: 1
        duration: Theme.anim.large
        onFinished: player.leaving = null
    }

    function close() {
        if (stageWindow) stageWindow.close()
        Nav.nowPlaying = false
    }
    function choose(tab) {
        UiPrefs.save({ sheetFolded: false, sheetTab: tab })
    }
    function menu() {
        const extras = Nav.playbackMenu(false).concat([
            { label: Api.t("visualizer"), icon: "graphic_eq", submenu: true, action: () => Nav.submenu(Nav.visualizerMenu()) }
        ])
        return (song ? Nav.trackMenu(song).concat([{ divider: true }]) : [])
            .concat([Nav.miniAction(), { divider: true }], extras)
    }
    Connections {
        target: Nav
        enabled: !player.stageWindow
        function onSheetRequested(name) {
            if (player.side === name && !player.folded) UiPrefs.set("sheetFolded", true)
            else player.choose(name)
        }
    }
    Shortcut { sequence: "Ctrl+="; enabled: player.visible && player.stageWindow; onActivated: Store.setNowPlayingScale(Store.nowPlayingScale + 0.1) }
    Shortcut { sequence: "Ctrl++"; enabled: player.visible && player.stageWindow; onActivated: Store.setNowPlayingScale(Store.nowPlayingScale + 0.1) }
    Shortcut { sequence: "Ctrl+-"; enabled: player.visible && player.stageWindow; onActivated: Store.setNowPlayingScale(Store.nowPlayingScale - 0.1) }
    Shortcut { sequence: "Ctrl+0"; enabled: player.visible && player.stageWindow; onActivated: Store.setNowPlayingScale(1) }

    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.AllButtons
        hoverEnabled: true
        onWheel: wheel => wheel.accepted = true
    }
    Rectangle {
        anchors.fill: parent
        id: tintLayer
        visible: UiPrefs.values.backdrop === "palette"
        property color tint: Theme.primaryContainer
        Behavior on tint { ColorAnimation { duration: Theme.anim.large } }
        gradient: Gradient {
            GradientStop { position: 0; color: tintLayer.tint }
            GradientStop { position: 1; color: Theme.surface }
        }
    }
    component Wash: Backdrop {
        property var track
        anchors.fill: parent
        image: UiPrefs.values.backdrop === "artwork" ? Api.art(track?.artwork || null, false) : ""
        darkening: player.darkening
        blurPixels: 48
    }
    Wash { track: player.leaving }
    Wash { track: player.song; opacity: player.reveal }

    Loader {
        id: sheetVisualizer
        objectName: "sheetVisualizer"
        // onLeft is already the physical side.
        LayoutMirroring.enabled: false
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        readonly property real beside: player.stacked ? 0 : layout.extent
        anchors.leftMargin: player.inset + (player.onLeft ? beside : 0)
        anchors.rightMargin: player.inset + (player.onLeft ? 0 : beside)
        anchors.bottomMargin: player.inset + (player.stacked ? layout.extent : 0)
        height: Math.min(220, Math.max(88, player.height * 0.26))
        active: player.showVisualizer && !player.radialVisualizer && player.visible
        sourceComponent: Visualizer {
            anchors.fill: parent
            behindText: true
            live: player.visible && player.progress > 0
        }
    }

    Item {
        visible: player.leadingInset > 0 || !!player.host?.customTitle
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        height: player.titlebarHeight
        WindowDrag {}
    }

    component HeaderButtons: Loader {
        id: group
        required property int side
        // GTK header bars put the end buttons at the left in RTL. KDE does not.
        readonly property bool atRight: (side === 1) !== (Desktop.gnome && Api.rtl)
        readonly property real room: active && item?.visible ? width + Theme.spacing.small : 0
        active: !!player.host
        x: atRight ? player.width - width - player.inset : player.inset
        y: closeButton.y + (closeButton.height - height) / 2
        z: 1
        sourceComponent: side === 1 && !Desktop.gnome && !Desktop.plasma ? plain : themed
        Component { id: themed; WindowButtons { side: group.side; host: player.host } }
        Component { id: plain; PlainWindowButtons { host: player.host } }
    }
    HeaderButtons { id: startButtons; side: 0 }
    HeaderButtons { id: endButtons; side: 1; objectName: "sheetWindowButtons" }

    IconButton {
        id: closeButton
        readonly property real beside: player.leadingInset + (startButtons.atRight === Api.rtl ? startButtons.room : endButtons.room)
        x: Api.rtl ? player.width - width - player.inset - beside : player.inset + beside
        y: player.inset
        icon: "expand_more"
        kind: "tonal"
        size: Theme.toolbarButton
        tip: Api.t("close")
        onClicked: player.close()
    }

    Item {
        id: layout
        anchors.fill: parent
        anchors.margins: player.inset
        anchors.topMargin: closeButton.y + closeButton.height + Theme.unit
        property real fraction: player.folded ? 0 : 1
        Behavior on fraction { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
        readonly property real extent: ((player.stacked ? height * 0.4 : width * 0.47) + player.inset) * fraction

        ColumnLayout {
            id: column
            objectName: "sheetStage"
            readonly property real revealReserve: player.folded && !player.stacked ? revealButton.width + Theme.spacing.normal : 0
            readonly property real available: Math.max(0, layout.width - (player.stacked ? 0 : layout.extent + revealReserve))
            width: Math.min(available, Theme.font.normal * 44 * Math.min(1.4, player.zoom))
            x: (available - width) / 2 + (player.onLeft && !player.stacked ? layout.extent + revealReserve : 0)
            height: layout.height - (player.stacked ? layout.extent + (player.folded ? revealButton.height : 0) : 0)
            spacing: player.tight ? Theme.unit / 2 : Theme.spacing.small

            Item {
                id: room
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.minimumHeight: Theme.spacing.large
                Loader {
                    anchors.centerIn: parent
                    width: room.width
                    height: Math.min(room.height, room.width * 9 / 16)
                    active: Store.trackVersion === "TRACK_VERSION_VIDEO" && player.visible
                    sourceComponent: MusicVideo { key: player.song?.key || "" }
                }
                Loader {
                    id: radialVisualizer
                    objectName: "radialVisualizer"
                    anchors.centerIn: parent
                    width: Math.min(room.width, room.height)
                    height: width
                    active: player.radialVisualizer && player.visible
                    sourceComponent: Visualizer {
                        anchors.fill: parent
                        coverSize: art.width * art.scale
                        live: player.visible && player.progress > 0
                    }
                }
                Item {
                    id: art
                    objectName: "sheetCover"
                    visible: Store.trackVersion !== "TRACK_VERSION_VIDEO"
                    anchors.centerIn: parent
                    width: Math.min(room.width, room.height, player.artLimit) * (player.radialVisualizer ? 0.62 : 1)
                    height: width
                    scale: !Theme.spatial || player.flying || Store.playing ? 1 : (Theme.material ? 0.92 : 0.94)
                    Behavior on scale {
                        enabled: Theme.spatial && !player.flying
                        NumberAnimation {
                            duration: Theme.anim.defaultSpatial
                            easing.type: Easing.BezierSpline
                            easing.bezierCurve: Theme.curve.defaultSpatial
                        }
                    }
                    Cover {
                        anchors.fill: parent
                        visible: !!player.leaving
                        artwork: player.leaving?.artwork || null
                        hq: true
                        radius: Theme.rounding.extraLarge
                    }
                    Cover {
                        id: currentArt
                        objectName: "heroArtwork"
                        // Keep the hero texture at one size while the bar and sheet use different UI scales.
                        parent: player.flying ? player.flightLayer : art
                        z: player.flying ? 11 : 0
                        width: art.width
                        height: width
                        transformOrigin: Item.TopLeft
                        readonly property rect frame: {
                            if (!player.flying) return Qt.rect(0, 0, width, height)
                            const start = player.barCover
                            const a = start.mapToItem(parent, Qt.rect(0, 0, start.width, start.height))
                            const b = art.mapToItem(parent, Qt.rect(0, 0, art.width, art.height))
                            const mix = (from, to) => from + player.progress * (to - from)
                            const size = mix(a.width, b.width)
                            return Qt.rect(mix(a.x, b.x), mix(a.y, b.y), size, size)
                        }
                        x: frame.x
                        y: frame.y
                        scale: width > 0 ? frame.width / width : 1
                        opacity: player.reveal
                        artwork: player.song?.artwork || null
                        hq: true
                        radius: Theme.rounding.extraLarge
                        // The page-sized cover is often cached. Show it until the large one arrives.
                        Cover {
                            objectName: "fullArtwork"
                            anchors.fill: parent
                            opacity: ready ? 1 : 0
                            artwork: parent.artwork
                            full: true
                            radius: parent.radius
                        }
                    }
                    MouseArea {
                        anchors.fill: parent
                        acceptedButtons: Qt.RightButton
                        enabled: !!player.song
                        onClicked: mouse => Nav.menu(Nav.trackMenu(player.song), art, mouse.x, mouse.y, currentArt, Nav.pictureName(player.song.title, player.song.artist))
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
                onChosen: value => { if (value !== Store.trackVersion) Store.setVersion(value) }
            }
            Item {
                Layout.fillWidth: true
                implicitHeight: title.implicitHeight
                Heading {
                    visible: !!player.leaving
                    opacity: 1 - player.reveal
                    text: player.leaving?.title || ""
                }
                Heading {
                    id: title
                    objectName: "sheetTitle"
                    opacity: player.reveal
                    text: player.song?.title || Api.t("nothing_playing")
                    MouseArea {
                        anchors.fill: parent
                        enabled: !!player.song
                        acceptedButtons: Qt.RightButton
                        onClicked: mouse => Nav.menu(Nav.trackMenu(player.song), title, mouse.x, mouse.y)
                    }
                }
            }
            RowLayout {
                Layout.alignment: Qt.AlignHCenter
                Layout.fillWidth: false
                Layout.maximumWidth: column.width
                spacing: Theme.unit
                ArtistLinks {
                    id: sheetArtist
                    objectName: "sheetArtist"
                    visible: !!text
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    Layout.maximumWidth: Math.ceil(implicitWidth)
                    horizontalAlignment: Text.AlignRight
                    track: player.song
                    color: player.subtle
                    hoverColor: Theme.m3onSurface
                    fontSize: player.tight ? Theme.font.normal : Theme.font.larger
                    allowFallbackSearch: true
                    onActivated: player.close()
                }
                AppText {
                    visible: !!player.song?.album && !!sheetArtist.text
                    text: "·"
                    color: player.subtle
                }
                Link {
                    objectName: "sheetAlbum"
                    Layout.fillWidth: true
                    Layout.maximumWidth: Math.ceil(implicitWidth)
                    clickable: !!player.song?.albumId
                    text: player.song?.album || ""
                    onOpen: if (player.song?.albumId) Nav.openAlbum(player.song.albumId, player.song.album)
                }
            }
            Link {
                objectName: "sheetOrigin"
                Layout.alignment: Qt.AlignHCenter
                Layout.maximumWidth: column.width
                text: player.origin ? Api.t("playing_from") + " " + player.origin.name : ""
                onOpen: player.origin.open()
            }
            RowLayout {
                Layout.alignment: Qt.AlignHCenter
                spacing: Theme.unit
                IconButton {
                    tip: Commands.tip("player.favorite", Api.t(player.liked ? "remove_from_favorites" : "add_to_favorites"))
                    disabled: !player.song
                    kind: Theme.material ? "tonal" : "standard"
                    toggle: Theme.material
                    checked: player.liked
                    icon: player.liked ? "favorite" : "favorite_border"
                    iconColor: Theme.material ? (player.liked ? Theme.m3onSecondary : Theme.m3onSecondaryContainer) : (player.liked ? Theme.error : player.subtle)
                    size: player.buttonSize
                    onClicked: Store.setFavorite(player.song.key, !player.liked)
                }
                IconButton {
                    objectName: "sheetDislike"
                    visible: !!Store.capabilities.dontRecommend
                    disabled: !player.song || player.liked
                    kind: Theme.material ? "tonal" : "standard"
                    tip: Api.t("dont_recommend")
                    icon: "remove"
                    ink: player.subtle
                    size: player.buttonSize
                    onClicked: Nav.dontRecommend(player.song)
                }
                IconButton {
                    tip: Api.t("share")
                    disabled: !player.song
                    kind: Theme.material ? "tonal" : "standard"
                    icon: "link"
                    ink: player.subtle
                    size: player.buttonSize
                    onClicked: Nav.copyLink(player.song)
                }
                IconButton {
                    id: more
                    objectName: "sheetMore"
                    kind: Theme.material ? "tonal" : "standard"
                    icon: "more_horiz"
                    ink: player.subtle
                    size: player.buttonSize
                    tip: Api.t("more_actions_for", { name: player.song?.title || "" })
                    onClicked: Nav.menu(player.menu(), more, 0, more.height)
                }
            }
            AppText {
                Layout.alignment: Qt.AlignHCenter
                Layout.maximumWidth: column.width
                visible: !!text
                text: player.stats
                color: player.subtle
                font.pixelSize: Theme.font.smaller
                elide: Text.ElideRight
            }
            SeekRow {
                objectName: "sheetSeek"
                Layout.fillHeight: false
                Layout.maximumHeight: implicitHeight
                visible: !player.useBar
                large: true
                remaining: true
                ink: player.subtle
                hit: Theme.spacing.extraLarge
            }
            Transport {
                large: true
                ink: player.subtle
                visible: !player.useBar
                spacing: player.tight ? Theme.spacing.smaller : Theme.spacing.larger
            }
            VolumeControl {
                objectName: "sheetVolume"
                ink: player.subtle
                large: true
                Layout.alignment: Qt.AlignHCenter
                visible: !player.useBar
                sliderWidth: Math.min(column.width * 0.6, Theme.font.normal * 18)
                buttonSize: player.buttonSize
            }
        }

        PaneSurface {
            id: pane
            objectName: "sheetPanel"
            floating: true
            width: player.stacked ? layout.width : layout.width * 0.47
            height: player.stacked ? layout.height * 0.4 : layout.height
            x: player.stacked ? 0 : player.onLeft ? layout.extent - player.inset - width : layout.width - layout.extent + player.inset
            y: player.stacked ? layout.height - layout.extent + player.inset : 0
            visible: layout.fraction > 0
            opacity: layout.fraction
            PlayerPanel {
                id: panel
                anchors.fill: parent
                kind: player.side
                sheet: true
                cornerRadius: pane.radius
                stacked: player.stacked
                onLeft: player.onLeft
                lyricSize: Theme.font.headline * player.zoom
                onChosen: tab => player.choose(tab)
                onFold: UiPrefs.set("sheetFolded", true)
            }
        }
        IconButton {
            id: revealButton
            objectName: "revealPanel"
            x: player.stacked ? (layout.width - width) / 2 : player.onLeft ? 0 : layout.width - width
            y: player.stacked ? layout.height - height : (layout.height - height) / 2
            visible: player.folded
            LayoutMirroring.enabled: false
            LayoutMirroring.childrenInherit: true
            icon: player.stacked ? "arrow_up" : player.onLeft ? "chevron_right" : "chevron_left"
            tip: Api.t("show_side_panel")
            kind: "tonal"
            onClicked: UiPrefs.set("sheetFolded", false)
        }
    }
    component Heading: AppText {
        width: parent.width
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
        maximumLineCount: 2
        elide: Text.ElideRight
        color: Theme.m3onSurface
        font.pixelSize: Math.min(Theme.font.headline * player.zoom, player.tight ? Theme.font.title : Theme.font.display)
        font.weight: Theme.weighted(Font.Bold, Math.min(Theme.font.headline * player.zoom, player.tight ? Theme.font.title : Theme.font.display))
    }
    component Link: AppText {
        id: link
        property bool clickable: true
        signal open()
        visible: !!text
        Layout.minimumWidth: 0
        color: link.clickable && hit.containsMouse ? Theme.m3onSurface : player.subtle
        font.pixelSize: player.tight ? Theme.font.normal : Theme.font.larger
        font.underline: link.clickable && hit.containsMouse
        elide: Text.ElideRight
        StateLayer {
            id: hit
            disabled: !link.clickable
            label: link.text
            onActivated: {
                player.close()
                link.open()
            }
        }
    }
}
