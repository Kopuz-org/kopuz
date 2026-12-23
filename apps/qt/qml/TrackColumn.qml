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

    activeFocusOnTab: tracks.length > 0
    Accessible.role: Accessible.List
    Keys.onUpPressed: column.move(column.current - 1)
    Keys.onDownPressed: column.move(column.current + 1)
    Keys.onReturnPressed: event => Nav.activateRow(rows.itemAt(column.current)?.trackRow, event.modifiers)
    Keys.onEnterPressed: event => Nav.activateRow(rows.itemAt(column.current)?.trackRow, event.modifiers)
    Keys.onMenuPressed: Nav.rowMenu(rows.itemAt(column.current)?.trackRow)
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
            Nav.rowMenu(rows.itemAt(column.current)?.trackRow)
        else
            return
        event.accepted = true
    }

    function move(to) {
        if (tracks.length === 0)
            return
        current = Math.max(0, Math.min(tracks.length - 1, to))
        const row = rows.itemAt(current)
        let view = column.parent
        while (view && view.contentY === undefined)
            view = view.parent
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
            property alias trackRow: row
            Layout.fillWidth: true
            Layout.fillHeight: false
            spacing: 0
            RowLayout {
                visible: column.multiDisc && (!entry.index || (column.tracks[entry.index - 1]?.discNumber || 1) !== (entry.modelData.discNumber || 1))
                Layout.topMargin: Theme.spacing.large
                Layout.bottomMargin: Theme.spacing.small
                Icon { name: "album"; color: Theme.primaryIndicator }
                AppText {
                    color: Theme.m3onSurface
                    text: Api.t("disc_heading", { number: entry.modelData.discNumber || 1 })
                    font.pixelSize: Theme.font.larger
                    font.weight: Font.DemiBold
                }
            }
            TrackRow {
                id: row
                Layout.fillWidth: true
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
