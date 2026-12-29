import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: column
    property var tracks: []
    property TrackTable table: null
    property var context: null
    property bool groupDiscs: false
    readonly property bool multiDisc: groupDiscs && tracks.some(track => (track.discNumber || 1) !== (tracks[0].discNumber || 1))
    readonly property bool samePlaylist: !!context?.playlist && Store.queueContext.playlist?.id === context.playlist.id
    property bool searchRadio: false
    property var catalogItems: []
    property bool selectable: true
    property bool numbered: false
    property bool showsAlbum: true
    property var extraMenu: null
    property var actions: []
    property bool primaryList: false
    property bool canDelete: false
    property bool menuDelete: canDelete
    property var removeRows: null
    property var reorder: null
    property Selection selection: Selection {
        rows: column.tracks
        selectable: column.selectable
        active: selectable && column.visible && column.primaryList && column.tracks.length > 0
        canDelete: column.canDelete
        menuDelete: column.menuDelete
        remove: column.removeRows
        onCursor: index => {
            column.forceActiveFocus()
            column.move(index)
        }
    }
    onVisibleChanged: if (!visible) selection.clear()
    onActiveFocusChanged: if (activeFocus && selectable) Nav.listFocus = selection
    Keys.onShortcutOverride: event => event.accepted = selectable && selection.handles(event)
    property int current: 0
    onTracksChanged: {
        Qt.callLater(selection.retain)
        current = Math.min(current, Math.max(0, tracks.length - 1))
    }

    // Whole pixels, as the layout rounds each row, or the difference adds up over a long list.
    readonly property real rowHeight: Math.ceil(table ? table.rowHeight : Math.max(Theme.trackHeight, Theme.font.normal * 2.5 + 10))
    readonly property Flickable view: {
        let item = parent
        while (item && !(item instanceof Flickable))
            item = item.parent
        return item
    }
    // Rows load a screen ahead, and in steps, so scrolling does not touch every row on each pixel.
    readonly property real stride: rowHeight * 10
    readonly property int band: {
        if (!view)
            return 0
        // mapFromItem is not tracked, so name what moves the list.
        view.contentY; view.contentHeight; y
        return Math.floor(mapFromItem(view, 0, 0).y / stride)
    }
    readonly property int reach: view ? Math.ceil(view.height / stride) + 2 : 0
    function shows(index, offsetY) {
        if (!view)
            return true
        const pos = multiDisc && offsetY > 0 ? offsetY : index * rowHeight
        const at = Math.floor(pos / stride)
        return at >= band - 2 && at <= band + reach
    }
    function currentRow() {
        const entry = rows.itemAt(current)
        if (entry)
            entry.loaded = true
        return entry?.trackRow ?? null
    }

    activeFocusOnTab: tracks.length > 0
    Accessible.role: Accessible.List
    Keys.onUpPressed: column.move(column.current - 1)
    Keys.onDownPressed: column.move(column.current + 1)
    Keys.onReturnPressed: event => Nav.activateRow(column.currentRow(), event.modifiers)
    Keys.onEnterPressed: event => Nav.activateRow(column.currentRow(), event.modifiers)
    Keys.onMenuPressed: Nav.rowMenu(column.currentRow())
    Keys.onPressed: event => {
        if (column.selectable && column.selection.handles(event)) {
            column.selection.key(event, column.current)
            return
        }
        if (event.key === Qt.Key_Home)
            column.move(0)
        else if (event.key === Qt.Key_End)
            column.move(column.tracks.length - 1)
        else if (event.key === Qt.Key_PageDown)
            column.move(column.current + 10)
        else if (event.key === Qt.Key_PageUp)
            column.move(column.current - 10)
        else if (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier))
            Nav.rowMenu(column.currentRow())
        else
            return
        event.accepted = true
    }

    function move(to) {
        if (tracks.length === 0)
            return
        current = Math.max(0, Math.min(tracks.length - 1, to))
        const row = rows.itemAt(current)
        if (!row || !view)
            return
        const top = row.mapToItem(view.contentItem, 0, 0).y
        const head = view.scrollEdges?.anchors.topMargin || 0
        const foot = view.bottomMargin
        const clampY = y => view.wheel ? view.wheel.clamp(y) : Math.max(view.originY - view.topMargin, Math.min(view.originY + view.contentHeight + view.bottomMargin - view.height, y))
        if (top < view.contentY + head)
            view.contentY = clampY(top - head - Theme.spacing.larger)
        else if (top + row.height > view.contentY + view.height - foot)
            view.contentY = clampY(top + row.height - view.height + Theme.spacing.larger + foot)
    }

    Layout.fillWidth: true
    Layout.fillHeight: false
    Layout.leftMargin: Theme.spacing.large
    Layout.rightMargin: Theme.spacing.large
    spacing: 0

    function playAt(index) {
        if (searchRadio && catalogItems[index]?.kind !== "CATALOG_ITEM_EPISODE")
            Store.play({ trackRadio: { key: tracks[index].key } })
        else if (samePlaylist)
            Store.jumpOr(index, tracks[index].key, () => Store.play(column.context, index))
        else if (column.context)
            Store.play(column.context, index)
        else
            Store.playTracks(column.tracks, index)
    }

    Repeater {
        id: rows
        model: column.tracks
        delegate: ColumnLayout {
            id: entry
            required property var modelData
            required property int index
            readonly property Item trackRow: slot.item
            readonly property bool near: column.shows(index, y)
            property bool loaded: near
            // A row being dragged has to outlive the scrolling it causes.
            onNearChanged: loaded = near || !!trackRow?.dragging
            Layout.fillWidth: true
            Layout.fillHeight: false
            spacing: 0
            Loader {
                active: column.multiDisc && (!entry.index || (column.tracks[entry.index - 1]?.discNumber || 1) !== (entry.modelData.discNumber || 1))
                visible: active
                Layout.topMargin: Theme.spacing.large
                Layout.bottomMargin: Theme.spacing.small
                sourceComponent: RowLayout {
                    Icon { name: "album"; color: Theme.primaryIndicator }
                    AppText {
                        color: Theme.m3onSurface
                        text: Api.t("disc_heading", { number: entry.modelData.discNumber || 1 })
                        font.pixelSize: Theme.font.larger
                        font.weight: Theme.weighted(Font.DemiBold, Theme.font.larger)
                    }
                }
            }
            Loader {
                id: slot
                Layout.fillWidth: true
                Layout.preferredHeight: column.rowHeight
                active: entry.loaded
                sourceComponent: TrackRow {
                    id: row
                    track: entry.modelData
                    table: column.table
                    reorder: column.reorder
                    position: entry.index
                    last: entry.index === column.tracks.length - 1
                    numbered: column.numbered
                    showsAlbum: column.showsAlbum
                    markCurrent: !column.context?.playlist || column.samePlaylist
                    selection: column.selectable ? column.selection : null
                    keyed: column.activeFocus && column.current === entry.index
                    onPlay: column.playAt(entry.index)
                    onMenu: (x, y) => {
                        let entries = Nav.trackMenu(entry.modelData, { actions: column.actions[entry.index], canDelete: column.menuDelete })
                        if (column.extraMenu)
                            entries = entries.concat([{ divider: true }], column.extraMenu(entry.modelData, entry.index))
                        Nav.menu(entries, row, x, y)
                    }
                }
            }
        }
    }
}
