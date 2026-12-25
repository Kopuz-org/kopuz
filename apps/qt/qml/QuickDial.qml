import QtQuick
import QtQuick.Layouts

Item {
    id: dial
    property var items: []
    property bool showHistory: true

    readonly property real innerWidth: Math.max(0, width - Theme.spacing.extraLarge * 2)
    readonly property int columns: Math.max(2, Math.round((innerWidth + Theme.spacing.normal) / UiPrefs.tileWidth))
    readonly property int perPage: columns * UiPrefs.values.dialRows
    readonly property int rows: Math.max(1, Math.min(UiPrefs.values.dialRows, Math.ceil(items.length / columns)))
    readonly property int pageCount: Math.max(1, Math.ceil(items.length / perPage))
    // Tab stops on this tile, and the arrows move it.
    property int cursor: 0
    function focusTile(at) {
        if (at < 0 || at >= items.length)
            return false
        shelf.showPage(Math.floor(at / perPage))
        shelf.viewport.forceLayout()
        shelf.viewport.itemAtIndex(Math.floor(at / perPage))?.focusTile(at % perPage)
        // Qt keeps the Tab stop of a tile that still has the focus.
        cursor = at
        return true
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
        rowHeight: tileWidth * dial.rows + Theme.spacing.normal * (dial.rows - 1)
        tileWidth: Math.max(0, Math.floor((dial.innerWidth - Theme.spacing.normal * (dial.columns - 1)) / dial.columns))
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
            function focusTile(at) { tiles.itemAt(at)?.focusTile() }
            width: shelf.pageWidth
            height: shelf.rowHeight
            columns: dial.columns
            spacing: Theme.spacing.normal
            Repeater {
                id: tiles
                model: dial.items.slice(grid.index * dial.perPage, (grid.index + 1) * dial.perPage)
                delegate: Item {
                    id: tile
                    required property var modelData
                    required property int index
                    readonly property int slot: grid.index * dial.perPage + index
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
                    height: width
                    visible: width > 0 && height > 0
                    readonly property real radius: art.software ? 0 : Theme.material ? Theme.rounding.normal : Theme.rounding.small
                    readonly property bool hovered: area.containsMouse || playArea.containsMouse
                    readonly property bool collection: modelData.kind === "album" || modelData.kind === "playlist" || modelData.kind === "artist"
                        || (modelData.kind === "catalog" && modelData.item && modelData.item.kind !== "CATALOG_ITEM_TRACK")

                    readonly property var item: modelData.item
                    readonly property bool playing: {
                        const kind = modelData.kind === "pin" ? item.kind : modelData.kind
                        if (kind === "album") return Store.playingAlbum(item.id)
                        if (kind === "playlist") return Store.queueContext.playlist?.id === item.id
                        if (kind === "track") return !!Store.track && Store.track.key === item.key
                        return false
                    }

                    function openItem() {
                        if (modelData.kind === "pin")
                            Store.openPin(modelData.item)
                        else if (modelData.kind === "album")
                            Nav.openAlbum(modelData.item.id, modelData.item.title)
                        else if (modelData.kind === "playlist")
                            Nav.open("PlaylistPage", { playlistId: modelData.item.id, title: modelData.item.name })
                        else if (modelData.kind === "artist")
                            Nav.openArtist(modelData.item.key, modelData.item.name)
                        else if (modelData.kind === "track")
                            Store.playTracks([modelData.item], 0)
                        else if (modelData.kind === "catalog")
                            Nav.openItem(modelData.item)
                    }

                    function playItem() {
                        const kind = modelData.kind === "pin" ? item.kind : modelData.kind === "catalog"
                            ? { CATALOG_ITEM_ALBUM: "album", CATALOG_ITEM_PLAYLIST: "playlist" }[item.kind] : modelData.kind
                        const track = modelData.kind === "catalog" ? item.track : kind === "track" ? item : null
                        if (track)
                            Store.playTracks([track], 0)
                        else if (kind === "album" || kind === "playlist")
                            Store.play({ [kind]: { id: item.id } })
                        else
                            openItem()
                    }

                    function openMenu(x, y) {
                        let entries = []
                        if (modelData.kind === "pin")
                            entries = Store.pinMenu(modelData.item)
                        else if (modelData.kind === "album")
                            entries = Nav.albumMenu(modelData.item)
                        else if (modelData.kind === "playlist")
                            entries = Nav.playlistMenu(modelData.item)
                        else if (modelData.kind === "track")
                            entries = Nav.trackMenu(modelData.item)
                        else if (modelData.kind === "catalog")
                            entries = Nav.catalogMenu(modelData.item)
                        if (entries.length > 0)
                            Nav.menu(entries, tile, x, y, art, tile.modelData.title)
                    }

                    Cover {
                        id: art
                        anchors.fill: parent
                        artwork: tile.modelData.artwork || null
                        icon: tile.modelData.icon || "album"
                        radius: tile.radius
                        scale: !Theme.material || !Theme.spatial ? 1 : area.pressed ? 0.97 : tile.hovered ? 1.02 : 1
                        Behavior on scale {
                            NumberAnimation {
                                duration: Theme.anim.defaultSpatial
                                easing.type: Easing.BezierSpline
                                easing.bezierCurve: Theme.curve.defaultSpatial
                            }
                        }
                    }

                    Rectangle {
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
                        color: "#ffffff"
                        label: tile.modelData.title || ""
                        focusable: tile.slot === Math.min(dial.cursor, dial.items.length - 1)
                        onActiveFocusChanged: if (activeFocus && dial.currentPage !== grid.index) shelf.showPage(grid.index)
                        acceptedButtons: Qt.LeftButton | Qt.RightButton
                        onActivated: tile.openItem()
                        onMenuRequested: (x, y) => tile.openMenu(x, y)
                    }

                    Rectangle {
                        visible: !!tile.modelData.pinned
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
                            color: "#ffffff"
                            font.pixelSize: Theme.font.smaller
                            font.weight: Font.DemiBold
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
                Behavior on width { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.OutCubic } }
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
