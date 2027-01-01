import QtQuick
import QtQuick.Layouts

Item {
    id: row
    property var track: ({})
    property int position: 0
    property bool first: position === 0
    property bool last: ListView.view ? position === ListView.view.count - 1 : false
    property TrackTable table: null
    // A handler above the row's mouse area would swallow its exit and leave the row lit.
    HoverHandler { id: pointer }
    readonly property bool hovered: pointer.hovered || keyed || activeFocus
    readonly property bool showPlay: hovered || (simple.item?.playHovered ?? false)
    property bool numbered: false
    property bool showsAlbum: true
    property bool indexed: !Theme.material && !numbered

    property var selection: null
    readonly property bool picking: !!selection && selection.count > 0
    property bool keyed: false
    readonly property bool selected: !!selection && selection.count > 0 && selection.has(selection.idFor(track))

    property var reorder: null
    readonly property alias dragging: dragger.active
    RowDrag {
        id: dragger
        kind: "tracks"
        position: row.position
        owner: row.selection
        label: (row.track.title || "") + (row.selected && row.selection.count > 1 ? " +" + (row.selection.count - 1) : "")
        collect: done => row.selected ? row.selection.resolve(done) : done([row.track])
    }
    RowDrop {
        enabled: !!row.reorder
        keys: ["tracks"]
        z: 4
        // Reordering moves one row. Refuse a multi-selection instead of dropping part of it.
        accepts: source => !!row.reorder && source.owner === row.selection && source.position !== row.position
            && !(row.selection?.count > 1 && row.selection.has(row.selection.idFor(row.selection.rows[source.position])))
        onPlaced: (source, after) => {
            const slot = row.position + Number(after)
            const to = slot > source.position ? slot - 1 : slot
            if (source.position !== to)
                row.reorder(source.position, to)
        }
    }

    signal play
    signal menu(real x, real y)
    readonly property string pictureName: Nav.pictureName(track.title, track.artist)
    property var menuCover: null

    function showMenu(x, y) {
        if (selected && selection.count > 1) {
            selection.showMenu(row, x, y)
            return
        }
        if (selection && !selected)
            selection.clear()
        menuCover = cells.item ? cells.item.thumbnail() : (simple.item?.cover ?? null)
        menu(x, y)
        menuCover = null
    }

    property bool markCurrent: true
    readonly property bool current: markCurrent && Store.track !== null && Store.track.key === track.key
    readonly property color ink: Theme.material && selected ? Theme.m3onPrimaryContainer
        : Theme.material && current ? (Theme.useArtworkAccent ? Theme.m3onPrimaryContainer : Theme.m3onSecondaryContainer) : Theme.m3onSurface
    readonly property color detail: Theme.material && (current || selected) ? ink : Theme.m3onSurfaceVariant
    readonly property color rowFill: Theme.material ? (selected || (current && Theme.useArtworkAccent) ? Theme.primaryContainer : current ? Theme.secondaryContainer : Theme.surfaceContainer) : Theme.textGround
    readonly property bool favorite: Store.isFavorite(track.key)

    implicitHeight: table ? table.rowHeight : Math.max(Theme.trackHeight, Theme.font.normal * 2.5 + 10)
    Accessible.role: Accessible.ListItem
    Accessible.name: (track.title || "") + (track.artist ? ", " + track.artist : "")
    Accessible.selected: selected

    Rectangle {
        anchors.fill: parent
        z: 3
        radius: Theme.rounding.small
        color: "transparent"
        border.width: 2
        border.color: Theme.primaryIndicator
        visible: Desktop.keyboardNavigation && row.keyed
    }

    Rectangle {
        anchors.fill: parent
        anchors.bottomMargin: Theme.material ? 2 : 0
        readonly property real outer: Theme.corner(16)
        readonly property real inner: Theme.corner(4)
        readonly property real activeRadius: Theme.corner(16)
        readonly property real pressedRadius: Theme.corner(16)
        radius: !Theme.material ? Theme.rounding.small : (row.current || row.selected) ? activeRadius : inner
        topLeftRadius: !Theme.material ? radius : area.pressed ? pressedRadius : (row.current || row.selected) ? activeRadius : row.first ? outer : inner
        topRightRadius: topLeftRadius
        bottomLeftRadius: !Theme.material ? radius : area.pressed ? pressedRadius : (row.current || row.selected) ? activeRadius : row.last ? outer : inner
        bottomRightRadius: bottomLeftRadius
        color: Theme.material ? row.rowFill
            : row.selected ? Theme.alpha(Theme.primary, 0.2) : row.current ? Theme.alpha(Theme.primary, 0.1) : "transparent"
        Behavior on color {
            ColorAnimation {
                duration: Theme.anim.effects
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.effects
            }
        }
        Behavior on radius {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }
        Behavior on topLeftRadius {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }
        Behavior on bottomLeftRadius {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }

        StateLayer {
            id: area
            focusable: false
            role: Accessible.ListItem
            color: row.ink
            label: [row.track?.title, row.track?.artist].filter(Boolean).join(", ")
            Accessible.onPressAction: row.play()
            radius: parent.radius
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            pressAndHoldInterval: 600
            onPressAndHold: mouse => {
                if (mouse.button === Qt.LeftButton && row.selection && !row.picking)
                    row.selection.click(row.position, Qt.ControlModifier)
            }
            onDoubleClicked: mouse => {
                if (mouse.button === Qt.LeftButton && !row.picking && mouse.modifiers === Qt.NoModifier)
                    row.play()
            }
            onClicked: mouse => {
                if (mouse.button === Qt.RightButton) {
                    row.showMenu(mouse.x, mouse.y)
                } else if ((!row.selection || !row.selection.click(row.position, mouse.modifiers))
                           && mouse.source === Qt.MouseEventSynthesizedByQt) {
                    row.play()
                }
            }
        }
    }

    Loader {
        id: cells
        anchors.fill: parent
        active: !!row.table
        sourceComponent: TrackCells { row: cells.owner; table: cells.owner.table }
        property var owner: row
    }

    Loader {
        id: simple
        anchors.fill: parent
        active: !row.table
        sourceComponent: RowLayout {
            readonly property bool playHovered: playArea.containsMouse
            readonly property Item cover: thumbnail
            anchors.fill: parent
            anchors.leftMargin: 8
            anchors.rightMargin: 12
            spacing: 14

            IconButton {
                visible: row.picking
                icon: row.selected ? "check" : "add"
                toggle: true
                checked: row.selected
                focusable: false
                size: Theme.spacing.extraLarge
                tip: row.track.title || ""
                onClicked: row.selection.click(row.position, Qt.ControlModifier)
            }
            AppText {
                visible: row.indexed && !row.picking
                Layout.preferredWidth: 24
                horizontalAlignment: Text.AlignRight
                text: row.position + 1
                color: row.current ? Theme.primaryText : row.detail
                font.pixelSize: Theme.font.normal
                font.features: { "tnum": 1 }
            }

            Item {
                Layout.preferredWidth: row.numbered ? 28 : Theme.trackImage
                Layout.preferredHeight: Theme.trackImage

                Cover {
                    id: thumbnail
                    objectName: "rowThumbnail"
                    anchors.fill: parent
                    visible: !row.numbered && Store.config.showRowImages !== false
                    artwork: row.track.artwork || null
                    radius: Theme.material ? Theme.corner(8) : Math.max(0, Theme.rounding.small - 2)
                }

                AppText {
                    anchors.centerIn: parent
                    visible: row.numbered && !row.showPlay && !row.current
                    text: row.track.trackNumber || row.position + 1
                    color: row.detail
                    font.pixelSize: Theme.font.normal
                    font.features: { "tnum": 1 }
                }

                Rectangle {
                    anchors.fill: parent
                    radius: row.numbered ? width / 2 : Theme.material ? Theme.corner(8) : Math.max(0, Theme.rounding.small - 2)
                    color: row.numbered ? "transparent" : Theme.alpha(Theme.scrim, 0.45)
                    objectName: "playOverlay"
                    visible: row.showPlay || row.current

                    Equalizer {
                        anchors.centerIn: parent
                        visible: row.current && Store.playing && !row.showPlay
                        color: row.numbered ? Theme.primaryText : "white"
                    }
                    Icon {
                        anchors.centerIn: parent
                        visible: row.showPlay || !Store.playing
                        name: "play"
                        size: 20
                        color: row.numbered ? Theme.primaryText : "white"
                    }
                }
                Rectangle {
                    objectName: "offlineMark"
                    readonly property bool downloaded: !!row.track.offline || Store.downloads.has(row.track.key)
                    visible: downloaded || !!row.track.cached
                    anchors.right: parent.right
                    anchors.bottom: parent.bottom
                    width: Theme.font.normal
                    height: width
                    radius: width / 2
                    color: downloaded ? Theme.primary : Theme.surfaceContainerHighest
                    Accessible.role: Accessible.Indicator
                    Accessible.name: Api.t(downloaded ? "offline_mark" : "cached_mark")
                    Icon {
                        anchors.centerIn: parent
                        name: parent.downloaded ? "check" : "save"
                        size: Theme.font.small
                        color: parent.downloaded ? Theme.m3onPrimary : Theme.m3onSurface
                    }
                    HoverHandler { id: mark }
                    Tooltip { shown: mark.hovered; text: Api.t(parent.downloaded ? "offline_mark" : "cached_mark") }
                }
                MouseArea {
                    id: playArea
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: row.play()
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                Layout.preferredWidth: 3
                spacing: 2

                AppText {
                    Layout.fillWidth: true
                    text: row.track.title || ""
                    color: row.current && !Theme.material ? Theme.primaryText : row.ink
                    font.pixelSize: Theme.font.larger
                    font.weight: Theme.weighted(row.current ? Font.DemiBold : Font.Normal, Theme.font.larger)
                    elide: Text.ElideRight
                }
                AppText {
                    Layout.fillWidth: true
                    text: row.track.artist || ""
                    color: row.detail
                    font.pixelSize: Theme.font.normal
                    elide: Text.ElideRight
                }
            }

            AppText {
                Layout.fillWidth: true
                Layout.preferredWidth: 2
                visible: row.showsAlbum && row.width > 640
                text: row.track.album || ""
                color: row.detail
                font.pixelSize: Theme.font.normal
                elide: Text.ElideRight
            }

            IconButton {
                icon: row.favorite ? "favorite" : "favorite_border"
                size: 32
                iconColor: row.favorite ? (Theme.material ? Theme.readable(Theme.tertiary, row.rowFill, 3) : Theme.primaryIndicator) : row.detail
                tip: row.favorite ? Api.t("remove_from_favorites") : Api.t("add_to_favorites")
                focusable: false
                opacity: row.favorite || area.containsMouse || containsMouse || focused ? 1 : 0
                onClicked: Store.setFavorite(row.track.key, !row.favorite)
            }

            IconButton {
                objectName: "trackActions"
                focusable: false
                icon: "more"
                iconColor: row.detail
                size: Theme.spacing.extraLarge
                tip: Api.t("palette_hint_actions")
                opacity: row.hovered || containsMouse || focused ? 1 : 0
                onClicked: {
                    const at = mapToItem(row, 0, height)
                    row.showMenu(at.x, at.y)
                }
            }
            AppText {
                Layout.preferredWidth: 48
                horizontalAlignment: Text.AlignRight
                text: row.track.durationMs ? Api.clock(row.track.durationMs) : ""
                color: row.detail
                font.pixelSize: Theme.font.normal
                font.features: { "tnum": 1 }
            }
        }
    }
}
