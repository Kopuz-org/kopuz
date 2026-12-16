import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: column
    property var tracks: []
    property var context: null
    property bool numbered: false
    property bool showsAlbum: true
    property var extraMenu: null
    property var actions: []
    property bool primaryList: false
    property bool canDelete: false
    property var removeRows: null
    property Selection selection: Selection {
        rows: column.tracks
        active: column.visible && column.primaryList && column.tracks.length > 0
        canDelete: column.canDelete
        remove: column.removeRows
        onCursor: index => {
            column.forceActiveFocus()
            column.move(index)
        }
    }
    onActiveFocusChanged: if (activeFocus) Nav.listFocus = selection
    Keys.onShortcutOverride: event => event.accepted = selection.handles(event)
    property int current: 0
    onTracksChanged: {
        Qt.callLater(selection.retain)
        current = Math.min(current, Math.max(0, tracks.length - 1))
    }

    activeFocusOnTab: tracks.length > 0
    Accessible.role: Accessible.List
    Keys.onUpPressed: column.move(column.current - 1)
    Keys.onDownPressed: column.move(column.current + 1)
    Keys.onReturnPressed: event => Nav.activateRow(rows.itemAt(column.current), event.modifiers)
    Keys.onEnterPressed: event => Nav.activateRow(rows.itemAt(column.current), event.modifiers)
    Keys.onMenuPressed: Nav.rowMenu(rows.itemAt(column.current))
    Keys.onPressed: event => {
        if (column.selection.handles(event)) {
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
            Nav.rowMenu(rows.itemAt(column.current))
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
        if (top < view.contentY)
            view.contentY = Math.max(0, top - 16)
        else if (top + row.height > view.contentY + view.height)
            view.contentY = Math.min(view.contentHeight - view.height, top + row.height - view.height + 16)
    }

    Layout.fillWidth: true
    Layout.leftMargin: Theme.spacing.large
    Layout.rightMargin: Theme.spacing.large
    spacing: 0

    function playAt(index) {
        if (column.context)
            Store.play(column.context, index)
        else
            Store.playTracks(column.tracks, index)
    }

    Repeater {
        id: rows
        model: column.tracks
        delegate: TrackRow {
            id: row
            required property var modelData
            required property int index
            Layout.fillWidth: true
            track: modelData
            position: index
            last: index === column.tracks.length - 1
            numbered: column.numbered
            showsAlbum: column.showsAlbum
            selection: column.selection
            keyed: column.activeFocus && column.current === index
            onPlay: column.playAt(index)
            onMenu: (x, y) => {
                let entries = Nav.trackMenu(modelData, () => column.playAt(index), column.actions[index] || null)
                if (column.extraMenu)
                    entries = entries.concat([{ divider: true }], column.extraMenu(modelData, index))
                Nav.menu(entries, row, x, y)
            }
        }
    }
}
