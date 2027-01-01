import QtQuick
import QtQuick.Layouts

Item {
    id: dial
    property var items: []
    property bool showHistory: true

    readonly property bool hasCatalogHistory: (Store.capabilities.pages || []).some(page => page.label?.value === "catalog_page_history")
    readonly property string randomPlaylist: Store.capabilities.randomPlaylist || ""
    readonly property bool showRandom: hasCatalogHistory || !!randomPlaylist || !!UiPrefs.values.quickDialRandom
    readonly property real innerWidth: Math.max(0, width - Theme.spacing.extraLarge * 2)
    readonly property real colGap: Theme.material ? Theme.spacing.small : Theme.spacing.normal
    readonly property real rowGap: Theme.material ? 2 : Theme.spacing.normal
    readonly property real cardHeight: Math.max(64, Theme.font.normal * 2 + Theme.spacing.large + 12)
    readonly property int columns: Math.max(2, Math.round((innerWidth + colGap) / (Theme.material ? Math.max(UiPrefs.tileWidth, 240) : UiPrefs.tileWidth)))
    readonly property int perPage: columns * UiPrefs.values.dialRows
    readonly property var tiles: {
        if (!showRandom || !items.length)
            return items
        const randomTile = { kind: "random", title: Api.t("shuffle"), icon: "shuffle", item: null, artwork: null, pinned: false }
        const at = Math.min(items.length, Math.max(0, perPage - 1))
        return items.slice(0, at).concat([randomTile], items.slice(at))
    }
    readonly property int rows: Math.max(1, Math.min(UiPrefs.values.dialRows, Math.ceil(tiles.length / columns)))
    readonly property int pageCount: Math.max(1, Math.ceil(tiles.length / perPage))
    property int cursor: 0
    function focusTile(at) {
        if (at < 0 || at >= tiles.length)
            return false
        shelf.showPage(Math.floor(at / perPage))
        shelf.viewport.forceLayout()
        shelf.viewport.itemAtIndex(Math.floor(at / perPage))?.focusTile(at % perPage)
        cursor = at
        return true
    }
    function openEntry(entry) {
        if (!entry)
            return
        if (entry.kind === "random")
            playRandom()
        else if (entry.kind === "pin")
            Store.openPin(entry.item)
        else if (entry.kind === "album")
            Nav.openAlbum(entry.item.id, entry.item.title)
        else if (entry.kind === "playlist")
            Nav.open("PlaylistPage", { playlistId: entry.item.id, title: entry.item.name })
        else if (entry.kind === "artist")
            Nav.openArtist(entry.item.key || entry.item.id, entry.item.name || entry.title)
        else if (entry.kind === "track")
            Store.playTracks([entry.item], 0)
        else if (entry.kind === "catalog")
            Nav.openItem(entry.item)
    }
    function playEntry(entry) {
        if (!entry)
            return
        if (entry.kind === "random") {
            playRandom()
            return
        }
        const item = entry.item
        const kind = entry.kind === "pin" ? item.kind : entry.kind === "catalog"
            ? { CATALOG_ITEM_ALBUM: "album", CATALOG_ITEM_PLAYLIST: "playlist", CATALOG_ITEM_ARTIST: "artist" }[item.kind] : entry.kind
        const track = entry.kind === "catalog" ? item.track : kind === "track" ? item : null
        if (track)
            Store.playTracks([track], 0)
        else if (kind === "album" || kind === "playlist")
            Store.play({ [kind]: { id: item.id } })
        else if (kind === "artist") {
            if (entry.kind === "catalog")
                Store.playCatalog(item)
            else if (item.key || item.id)
                Store.play({ artistKey: item.key || item.id })
            else
                openEntry(entry)
        } else if (entry.kind === "catalog" && item)
            Store.playCatalog(item)
        else
            openEntry(entry)
    }
    function playRandom() {
        if (randomPlaylist) {
            Store.play({ playlistRadio: { id: randomPlaylist } })
            return
        }
        const candidates = items.filter(entry => !(entry.kind === "pin" && entry.item?.kind === "folder"))
        const pool = candidates.length ? candidates : items
        if (!pool.length)
            return
        playEntry(pool[Math.floor(Math.random() * pool.length)])
    }
    readonly property int currentPage: Math.min(pageCount - 1, shelf.currentPage)
    onCurrentPageChanged: if (!shelf.viewport.activeFocus && Math.floor(cursor / perPage) !== currentPage) cursor = currentPage * perPage

    Layout.fillWidth: true
    implicitHeight: dialLayout.implicitHeight

    Column {
        id: dialLayout
        anchors.left: parent.left
        anchors.right: parent.right
        spacing: Theme.spacing.normal

    Shelf {
        id: shelf
        width: parent.width
        scrollBar: false
        title: Api.t("qt_dial")
        fadeEdges: false
        rowHeight: (Theme.material ? dial.cardHeight : tileWidth) * dial.rows + dial.rowGap * (dial.rows - 1)
        tileWidth: Math.max(0, Math.floor((dial.innerWidth - dial.colGap * (dial.columns - 1)) / dial.columns))
        actions: TextButton {
            visible: dial.showHistory
            kind: "outlined"
            text: Api.t("queue_history")
            onClicked: Nav.go("stats")
        }
        model: dial.pageCount
        delegate: Grid {
            id: grid
            required property int index
            readonly property var pageItems: dial.tiles.slice(grid.index * dial.perPage, (grid.index + 1) * dial.perPage)
            function focusTile(at) { tiles.itemAt(at)?.focusTile() }
            width: shelf.pageWidth
            height: shelf.rowHeight
            columns: dial.columns
            columnSpacing: dial.colGap
            rowSpacing: dial.rowGap
            Repeater {
                id: tiles
                model: grid.pageItems
                delegate: Item {
                    id: tile
                    required property var modelData
                    required property int index
                    readonly property bool isRandom: modelData.kind === "random"
                    objectName: isRandom ? "quickDialRandom" : ""
                    readonly property int slot: grid.index * dial.perPage + index
                    readonly property int col: index % dial.columns
                    readonly property int rowIdx: Math.floor(index / dial.columns)
                    readonly property int colRows: Math.floor((grid.pageItems.length - 1 - col) / dial.columns) + 1
                    readonly property bool colFirst: rowIdx === 0
                    readonly property bool colLast: rowIdx === colRows - 1
                    readonly property real outerCorner: Theme.corner(20)
                    readonly property real innerCorner: Math.min(4, Theme.rounding.small)
                    readonly property real pressCorner: Math.min(12, Theme.rounding.small)
                    readonly property real topCorner: area.pressed ? pressCorner : (colFirst ? outerCorner : innerCorner)
                    readonly property real bottomCorner: area.pressed ? pressCorner : (colLast ? outerCorner : innerCorner)
                    function focusTile() { area.forceActiveFocus(Qt.TabFocusReason) }
                    function step(event) {
                        const by = { [Qt.Key_Left]: Api.rtl ? 1 : -1, [Qt.Key_Right]: Api.rtl ? -1 : 1,
                            [Qt.Key_Up]: -dial.columns, [Qt.Key_Down]: dial.columns }[event.key]
                        return Nav.plain(event) && by ? by : 0
                    }
                    Keys.onShortcutOverride: event => event.accepted = step(event) !== 0
                    Keys.onPressed: event => {
                        const by = step(event)
                        event.accepted = by !== 0 && dial.focusTile(slot + by)
                    }
                    width: shelf.tileWidth
                    height: Theme.material ? dial.cardHeight : width
                    visible: width > 0 && height > 0
                    readonly property real radius: art.software ? 0 : Theme.material ? Theme.rounding.normal : Theme.rounding.small
                    readonly property bool hovered: area.containsMouse || playArea.containsMouse || materialPlayArea.containsMouse
                    readonly property bool collection: !isRandom && (modelData.kind === "album" || modelData.kind === "playlist" || modelData.kind === "artist"
                        || (modelData.kind === "catalog" && modelData.item && modelData.item.kind !== "CATALOG_ITEM_TRACK"))

                    readonly property var item: modelData.item
                    readonly property string subtitle: {
                        if (isRandom || !item) return ""
                        if (modelData.kind === "catalog") return item.subtitle || item.track?.artist || ""
                        if (modelData.kind === "playlist") return item.trackKeys ? Api.t("track_count", { count: item.trackKeys.length }) : ""
                        return item.artist || item.subtitle || ""
                    }
                    readonly property bool playing: {
                        if (isRandom || !item) return false
                        const kind = modelData.kind === "pin" ? item.kind : modelData.kind
                        if (kind === "album") return Store.playingAlbum(item.id)
                        if (kind === "playlist") return Store.queueContext.playlist?.id === item.id
                        if (kind === "artist") return Store.playingArtist(item.key || item.id)
                        if (kind === "track") return !!Store.track && Store.track.key === item.key
                        return false
                    }

                    function openItem() { dial.openEntry(modelData) }
                    function playItem() { dial.playEntry(modelData) }

                    function openMenu(x, y) {
                        if (isRandom)
                            return
                        let entries = []
                        if (modelData.kind === "pin")
                            entries = Store.pinMenu(modelData.item)
                        else if (modelData.kind === "album")
                            entries = Nav.albumMenu(modelData.item)
                        else if (modelData.kind === "playlist")
                            entries = Nav.playlistMenu(modelData.item)
                        else if (modelData.kind === "artist")
                            entries = Nav.artistMenu(modelData.item)
                        else if (modelData.kind === "track")
                            entries = Nav.trackMenu(modelData.item)
                        else if (modelData.kind === "catalog")
                            entries = Nav.catalogMenu(modelData.item)
                        if (entries.length > 0)
                            Nav.menu(entries, tile, x, y, Theme.material ? materialArt : art, tile.modelData.title)
                    }

                    Rectangle {
                        id: card
                        anchors.fill: parent
                        color: !Theme.material ? "transparent" : tile.isRandom ? Theme.primaryContainer : Theme.surfaceContainerHigh
                        radius: tile.radius
                        topLeftRadius: Theme.material ? tile.topCorner : tile.radius
                        topRightRadius: topLeftRadius
                        bottomLeftRadius: Theme.material ? tile.bottomCorner : tile.radius
                        bottomRightRadius: bottomLeftRadius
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
                        Behavior on color { ColorAnimation { duration: Theme.anim.effects } }

                        Cover {
                            id: art
                            anchors.fill: parent
                            visible: !Theme.material && !tile.isRandom
                            artwork: tile.modelData.artwork || null
                            icon: tile.modelData.icon || "album"
                            radius: tile.radius
                        }

                        Rectangle {
                            visible: !Theme.material && tile.isRandom
                            anchors.fill: parent
                            radius: tile.radius
                            color: Theme.surfaceContainerHigh
                            border.width: 1
                            border.color: Theme.outlineVariant
                            Icon {
                                anchors.centerIn: parent
                                name: "shuffle"
                                size: Math.max(24, Math.min(44, Math.round(tile.width * 0.28)))
                                color: Theme.m3onSurface
                            }
                        }

                        Rectangle {
                            visible: !Theme.material && !tile.isRandom
                            anchors.fill: parent
                            radius: tile.radius
                            gradient: Gradient {
                                GradientStop { position: 0.0; color: tile.modelData.pinned ? Qt.rgba(0, 0, 0, 0.28) : "transparent" }
                                GradientStop { position: 0.45; color: "transparent" }
                                GradientStop { position: 1.0; color: Qt.rgba(0, 0, 0, 0.78) }
                            }
                        }

                        StateLayer {
                            id: area
                            radius: tile.radius
                            color: tile.isRandom ? (Theme.material ? Theme.m3onPrimaryContainer : Theme.m3onSurface) : (Theme.material ? Theme.m3onSurface : "#ffffff")
                            label: tile.modelData.title || ""
                            focusable: tile.slot === Math.min(dial.cursor, dial.tiles.length - 1)
                            onActiveFocusChanged: if (activeFocus && dial.currentPage !== grid.index) shelf.showPage(grid.index)
                            acceptedButtons: tile.isRandom ? Qt.LeftButton : (Qt.LeftButton | Qt.RightButton)
                            onActivated: tile.openItem()
                            onMenuRequested: (x, y) => tile.openMenu(x, y)
                        }

                        RowLayout {
                            visible: Theme.material
                            anchors.fill: parent
                            anchors.margins: 8
                            spacing: 10

                            Item {
                                Layout.preferredWidth: 48
                                Layout.preferredHeight: 48
                                Cover {
                                    id: materialArt
                                    anchors.fill: parent
                                    visible: !tile.isRandom
                                    artwork: tile.modelData.artwork || null
                                    icon: tile.modelData.icon || "album"
                                    radius: materialArt.software ? 0 : Theme.rounding.small
                                }
                                Rectangle {
                                    anchors.fill: parent
                                    visible: tile.isRandom
                                    radius: Theme.rounding.small
                                    color: Theme.alpha(Theme.m3onPrimaryContainer, 0.14)
                                    Icon {
                                        anchors.centerIn: parent
                                        name: "shuffle"
                                        size: 22
                                        color: Theme.m3onPrimaryContainer
                                    }
                                }
                                Rectangle {
                                    visible: !tile.isRandom && !!tile.modelData.pinned
                                    anchors.left: parent.left
                                    anchors.top: parent.top
                                    anchors.margins: 3
                                    width: 18
                                    height: 18
                                    radius: 9
                                    color: Qt.rgba(0, 0, 0, 0.6)
                                    Icon {
                                        anchors.centerIn: parent
                                        name: "star"
                                        size: 11
                                        color: "#ffffff"
                                    }
                                }
                                Rectangle {
                                    visible: !tile.isRandom
                                    anchors.fill: parent
                                    radius: materialArt.radius
                                    color: Qt.rgba(0, 0, 0, 0.42)
                                    opacity: tile.hovered ? 1 : 0
                                    Behavior on opacity { NumberAnimation { duration: Theme.anim.small } }
                                    Rectangle {
                                        anchors.centerIn: parent
                                        width: 32
                                        height: 32
                                        radius: materialPlayArea.pressed ? 10 : 16
                                        color: Theme.primaryContainer
                                        scale: tile.hovered || !Theme.spatial ? 1 : 0.75
                                        Behavior on scale {
                                            NumberAnimation {
                                                duration: Theme.anim.fastSpatial
                                                easing.type: Easing.BezierSpline
                                                easing.bezierCurve: Theme.curve.fastSpatial
                                            }
                                        }
                                        Behavior on radius {
                                            NumberAnimation {
                                                duration: Theme.anim.fastSpatial
                                                easing.type: Easing.BezierSpline
                                                easing.bezierCurve: Theme.curve.fastSpatial
                                            }
                                        }
                                        Icon {
                                            anchors.centerIn: parent
                                            name: tile.playing && Store.playing ? "pause" : "play"
                                            size: 16
                                            color: Theme.m3onPrimaryContainer
                                        }
                                        MouseArea {
                                            id: materialPlayArea
                                            anchors.fill: parent
                                            hoverEnabled: true
                                            cursorShape: Qt.PointingHandCursor
                                            onClicked: tile.playing ? Store.toggle() : tile.playItem()
                                        }
                                    }
                                }
                            }

                            ColumnLayout {
                                Layout.fillWidth: true
                                Layout.minimumWidth: 0
                                spacing: 2
                                AppText {
                                    Layout.fillWidth: true
                                    Layout.minimumWidth: 0
                                    text: tile.modelData.title || ""
                                    color: tile.isRandom ? Theme.m3onPrimaryContainer : tile.playing ? Theme.primaryText : Theme.m3onSurface
                                    font.pixelSize: Theme.font.normal
                                    font.weight: Theme.weighted(Font.DemiBold, Theme.font.normal)
                                    elide: Text.ElideRight
                                    maximumLineCount: 1
                                }
                                AppText {
                                    Layout.fillWidth: true
                                    Layout.minimumWidth: 0
                                    visible: tile.subtitle.length > 0
                                    text: tile.subtitle
                                    color: tile.isRandom ? Theme.m3onPrimaryContainer : Theme.m3onSurfaceVariant
                                    font.pixelSize: Theme.font.smaller
                                    elide: Text.ElideRight
                                    maximumLineCount: 1
                                }
                            }

                            Icon {
                                visible: tile.collection
                                name: "chevron_right"
                                size: 16
                                color: Theme.m3onSurfaceVariant
                            }
                        }
                    }

                    Rectangle {
                        visible: !Theme.material && !!tile.modelData.pinned
                        anchors.left: parent.left
                        anchors.top: parent.top
                        anchors.margins: 8
                        width: 24
                        height: 24
                        radius: 12
                        color: Qt.rgba(0, 0, 0, 0.55)
                        Icon {
                            anchors.centerIn: parent
                            name: "star"
                            size: 14
                            color: "#ffffff"
                        }
                    }

                    Rectangle {
                        id: playButton
                        visible: !Theme.material && !tile.isRandom
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.margins: 6
                        width: 34
                        height: 34
                        radius: playArea.pressed ? 10 : 17
                        color: Theme.primaryContainer
                        opacity: tile.hovered ? 1 : 0
                        scale: tile.hovered || !Theme.spatial ? 1 : 0.7
                        Behavior on opacity { NumberAnimation { duration: Theme.anim.small } }
                        Behavior on scale {
                            NumberAnimation {
                                duration: Theme.anim.fastSpatial
                                easing.type: Easing.BezierSpline
                                easing.bezierCurve: Theme.curve.fastSpatial
                            }
                        }
                        Icon {
                            anchors.centerIn: parent
                            name: tile.playing && Store.playing ? "pause" : "play"
                            size: 18
                            color: Theme.m3onPrimaryContainer
                        }
                        MouseArea {
                            id: playArea
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: tile.playing ? Store.toggle() : tile.playItem()
                        }
                    }

                    RowLayout {
                        visible: !Theme.material
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                        anchors.leftMargin: 8
                        anchors.rightMargin: 6
                        anchors.bottomMargin: 6
                        spacing: 2

                        AppText {
                            Layout.fillWidth: true
                            text: tile.modelData.title || ""
                            color: tile.isRandom ? Theme.m3onSurface : "#ffffff"
                            font.pixelSize: Theme.font.smaller
                            font.weight: Theme.weighted(Font.DemiBold, Theme.font.smaller)
                            elide: Text.ElideRight
                            maximumLineCount: 1
                        }

                        Icon {
                            visible: tile.collection
                            name: "chevron_right"
                            size: 14
                            color: "#ffffff"
                        }
                    }
                }
            }
        }
    }

    Row {
        anchors.horizontalCenter: parent.horizontalCenter
        visible: dial.pageCount > 1
        spacing: 6
        Repeater {
            model: dial.pageCount
            delegate: Rectangle {
                required property int index
                width: dial.currentPage === index ? 18 : 6
                height: 6
                radius: 3
                color: dial.currentPage === index ? Theme.primaryIndicator : Theme.outlineVariant
                Behavior on width {
                    NumberAnimation {
                        duration: Theme.anim.fastSpatial
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.fastSpatial
                    }
                }
                Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
                MouseArea {
                    anchors.fill: parent
                    anchors.margins: -4
                    cursorShape: Qt.PointingHandCursor
                    onClicked: shelf.showPage(index)
                }
            }
        }
    }
    }
}
