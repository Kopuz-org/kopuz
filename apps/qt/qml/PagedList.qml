import QtQuick
import QtQuick.Controls.Basic

ListView {
    id: list
    property string call
    property var request: ({})
    property var items: reply => []
    property int stamp: 0
    property int pageSize: 200
    property string folder: ""
    onFolderChanged: reset()

    property TrackTable table: null
    function extend(to) {
        if (to < rows.length) {
            selection.click(to, Qt.ShiftModifier)
            return
        }
        if (!selection.fetchAll || selection.resolving || to >= total)
            return
        const mine = serial
        const revision = selection.revision
        selection.resolving = true
        selection.fetchAll(items => {
            if (!list || mine !== list.serial || revision !== list.selection.revision)
                return
            list.selection.resolving = false
            list.serial++
            list.loading = false
            list.total = items.length
            list.loadedRows = items
            if (items.length)
                list.selection.click(Math.min(to, items.length - 1), Qt.ShiftModifier)
        }, error => {
            if (list && mine === list.serial && revision === list.selection.revision) {
                list.selection.resolving = false
                Store.raise(error.message, "NOTICE_LEVEL_ERROR")
            }
        })
    }
    property var loadedRows: []
    readonly property var rows: table ? table.sortedRows(loadedRows) : loadedRows
    readonly property bool whole: !!folder || !!table?.whole
    readonly property bool stale: !done && loading && rows.length > 0
    enabled: !stale
    opacity: stale ? 0.55 : 1
    onWholeChanged: if (call) reset()
    property Selection selection: Selection {
        rows: list.rows
        total: list.total
        active: list.visible
        fetchAll: list.whole ? null : (done, fail) => Api.all(list.call, list.request,
            list.items, done, fail)
        onCursor: index => {
            list.forceActiveFocus()
            list.currentIndex = index
        }
    }
    property int total: 0
    property bool loading: false
    property bool seekingEnd: false
    onActiveFocusChanged: if (!activeFocus) seekingEnd = false
    onMovementStarted: seekingEnd = false
    property int serial: 0
    property bool done: false
    property string failure: ""
    property bool inlineEmpty: false
    property alias headerInset: edgeBar.headerInset
    property string emptyIcon: "note"
    property string emptyTitle: Api.t("catalog_page_empty")
    property string emptyDetail: ""
    property string emptyActionLabel: ""
    signal emptyAction()

    model: rows
    clip: true
    readonly property real controls: Nav.floatingInset
    readonly property alias scrollEdges: edgeBar.edges
    bottomMargin: (contentHeight > height ? Theme.spacing.large : 0) + controls
    boundsBehavior: Flickable.StopAtBounds
    property Wheel wheel: Wheel { flick: list }
    reuseItems: true
    cacheBuffer: 600
    ScrollBar.vertical: ThemedScrollBar {
        id: edgeBar
        controlInset: list.controls
        sideInset: list.leftMargin
    }

    activeFocusOnTab: true
    keyNavigationEnabled: true
    highlightFollowsCurrentItem: true
    highlightMoveDuration: Theme.anim.small
    highlight: FocusHighlight { view: list }
    Accessible.role: Accessible.List
    Keys.onShortcutOverride: event => event.accepted = Nav.boundary(event) || selection.handles(event) || (event.key === Qt.Key_Return || event.key === Qt.Key_Enter)
    Keys.onReturnPressed: event => Nav.activateRow(currentItem, event.modifiers)
    Keys.onEnterPressed: event => Nav.activateRow(currentItem, event.modifiers)
    Keys.onMenuPressed: Nav.rowMenu(currentItem)
    Keys.onPressed: event => {
        if (Nav.boundary(event)) {
            event.accepted = true
            Nav.jumpPaged(list, event.key === Qt.Key_End)
            return
        }
        if (selection.count && (event.modifiers & Qt.ShiftModifier) && event.key === Qt.Key_End) {
            event.accepted = true
            list.extend(list.total - 1)
        } else if (selection.handles(event))
            selection.key(event, currentIndex)
        else if (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier)) {
            event.accepted = true
            Nav.rowMenu(currentItem)
        }
    }

    property bool dirty: false
    onRequestChanged: reset()
    onStampChanged: {
        if (visible) reset(true)
        else dirty = true
    }
    onVisibleChanged: {
        if (visible && dirty) {
            dirty = false
            reset(true)
        }
    }
    property bool created: false
    Component.onCompleted: {
        created = true
        reset()
    }

    // A refresh reads back as many rows as were shown and keeps the place in them.
    property int held: 0
    function reset(refresh = false) {
        if (!created)
            return
        held = refresh ? loadedRows.length : 0
        seekingEnd = false
        if (!refresh)
            selection.clear()
        serial += 1
        selection.resolving = false
        loading = false
        done = false
        failure = ""
        total = 0
        more()
    }

    function keepPlace(at) {
        if (done || held)
            contentY = wheel.clamp(originY + at)
        else
            positionViewAtBeginning()
        held = 0
    }

    function more() {
        if (loading || (done && rows.length >= total))
            return
        loading = true
        const mine = serial
        if (whole) {
            // FolderRequest cannot carry the other filters or their ordering.
            const prefix = folder.replace(/[\\/]+$/, "") + "/"
            Api.all(call, request, reply => reply.items || [], tracks => {
                if (!list || mine !== list.serial)
                    return
                const at = list.contentY - list.originY
                list.loadedRows = !list.folder ? tracks : tracks.filter(track => track.key.replace(/\\/g, "/").startsWith(prefix.replace(/\\/g, "/")))
                list.total = list.loadedRows.length
                list.keepPlace(at)
                list.loading = false
                list.done = true
                list.selection.retain()
            }, error => {
                if (list && mine === list.serial) {
                    list.loadedRows = []
                    list.loading = false
                    list.failure = error.message || Api.t("library_read_failed")
                }
            })
            return
        }
        const body = Object.assign({}, request, { page: { offset: done ? rows.length : 0, limit: done ? pageSize : Math.max(pageSize, held) } })
        Api.call(call, body, reply => {
            if (!list || mine !== list.serial)
                return
            const got = list.items(reply)
            list.total = reply.total || 0
            const at = list.contentY - list.originY
            list.loadedRows = list.done ? list.loadedRows.concat(got) : got
            list.keepPlace(at)
            list.loading = false
            list.done = true
            list.failure = ""
            if (got.length === 0)
                list.total = list.rows.length
            list.selection.retain()
            if (list.seekingEnd)
                Nav.jumpPaged(list, true)
        }, error => {
            if (!list || mine !== list.serial)
                return
            list.loading = false
            list.seekingEnd = false
            if (!list.done)
                list.loadedRows = []
            if (list.rows.length === 0)
                list.failure = error.message || Api.t("qt_error")
            else
                Store.raise(error.message, "NOTICE_LEVEL_ERROR")
        })
    }

    onContentYChanged: {
        if (!loading && contentY + height > originY + contentHeight - 1200)
            more()
    }

    footer: LoadingBands {
        width: list.width - list.leftMargin - list.rightMargin
        tiles: false
        rows: list.done && list.loading ? Math.max(0, Math.min(4, list.total - list.rows.length)) : 0
        TapHandler {
            acceptedModifiers: Qt.ShiftModifier
            enabled: list.selection.count > 0 && parent.rows > 0
            onTapped: point => list.extend(list.rows.length + Math.floor(point.position.y / (parent.height + parent.spacing) * parent.rows))
        }
    }

    LoadingBands {
        parent: list
        x: list.leftMargin
        y: list.headerItem?.height || 0
        width: list.width - list.leftMargin - list.rightMargin
        tiles: false
        rows: 14
        visible: list.loading && list.rows.length === 0
    }

    EmptyState {
        parent: list
        anchors.centerIn: parent
        visible: !list.inlineEmpty && list.rows.length === 0 && !list.loading && (list.done || list.failure !== "")
        error: list.failure !== ""
        icon: list.emptyIcon
        title: list.failure !== "" ? Api.t("settings_read_failed") : list.emptyTitle
        detail: list.failure !== "" ? list.failure : list.emptyDetail
        actionLabel: list.failure !== "" ? Api.t("update_retry") : list.emptyActionLabel
        onAction: list.failure !== "" ? list.reset() : list.emptyAction()
    }
}
