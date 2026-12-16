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

    property var rows: []
    property Selection selection: Selection {
        rows: list.rows
        total: list.total
        active: list.visible
        fetchAll: list.folder ? null : (done, fail) => Api.all(list.call, list.request,
            reply => ({ items: list.items(reply), total: reply.total || 0 }), done, fail)
        onCursor: index => {
            list.forceActiveFocus()
            list.currentIndex = index
        }
    }
    property int total: 0
    property bool loading: false
    property int serial: 0
    property bool done: false
    property string failure: ""
    property string emptyIcon: "note"
    property string emptyTitle: Api.t("catalog_page_empty")
    property string emptyDetail: ""
    property string emptyActionLabel: ""
    signal emptyAction()

    model: rows
    clip: true
    bottomMargin: 24
    boundsBehavior: Flickable.StopAtBounds
    property Wheel wheel: Wheel { flick: list }
    reuseItems: true
    cacheBuffer: 600
    ScrollBar.vertical: ThemedScrollBar {}

    activeFocusOnTab: true
    keyNavigationEnabled: true
    highlightFollowsCurrentItem: true
    highlightMoveDuration: Theme.anim.small
    highlight: FocusHighlight { view: list }
    Accessible.role: Accessible.List
    Keys.onShortcutOverride: event => event.accepted = selection.handles(event) || (event.key === Qt.Key_Return || event.key === Qt.Key_Enter)
    Keys.onReturnPressed: event => Nav.activateRow(currentItem, event.modifiers)
    Keys.onEnterPressed: event => Nav.activateRow(currentItem, event.modifiers)
    Keys.onMenuPressed: Nav.rowMenu(currentItem)
    Keys.onPressed: event => {
        if (selection.handles(event))
            selection.key(event, currentIndex)
        else if (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier)) {
            event.accepted = true
            Nav.rowMenu(currentItem)
        }
    }

    onRequestChanged: reset()
    onStampChanged: reset(true)
    Component.onCompleted: reset()

    function reset(refresh = false) {
        if (!refresh)
            selection.clear()
        serial += 1
        loading = false
        done = false
        failure = ""
        total = 0
        rows = []
        more()
    }

    function more() {
        if (loading || (done && rows.length >= total))
            return
        loading = true
        const mine = serial
        if (folder) {
            // FolderRequest cannot carry the other filters or their ordering.
            const prefix = folder.replace(/[\\/]+$/, "") + "/"
            Api.all(call, request, reply => ({ items: reply.items || [], total: reply.total || 0 }), tracks => {
                if (!list || mine !== list.serial)
                    return
                list.rows = tracks.filter(track => track.key.replace(/\\/g, "/").startsWith(prefix.replace(/\\/g, "/")))
                list.total = list.rows.length
                list.loading = false
                list.done = true
                list.selection.retain()
            }, error => {
                if (list && mine === list.serial) {
                    list.loading = false
                    list.failure = error.message || Api.t("library_read_failed")
                }
            })
            return
        }
        const body = Object.assign({}, request, { page: { offset: rows.length, limit: pageSize } })
        Api.call(call, body, reply => {
            if (!list || mine !== list.serial)
                return
            const got = list.items(reply)
            list.total = reply.total || 0
            const at = list.contentY
            list.rows = list.rows.concat(got)
            list.contentY = at
            list.loading = false
            list.done = true
            list.failure = ""
            if (got.length === 0)
                list.total = list.rows.length
            list.selection.retain()
        }, error => {
            if (!list || mine !== list.serial)
                return
            list.loading = false
            if (list.rows.length === 0)
                list.failure = error.message || qsTr("Something went wrong")
            else
                Store.raise(error.message, "NOTICE_LEVEL_ERROR")
        })
    }

    onContentYChanged: {
        if (!loading && contentY + height > contentHeight - 1200)
            more()
    }

    Loading {
        parent: list
        anchors.centerIn: parent
        size: 36
        visible: list.loading && list.rows.length === 0
    }

    EmptyState {
        parent: list
        anchors.centerIn: parent
        visible: list.rows.length === 0 && !list.loading && (list.done || list.failure !== "")
        error: list.failure !== ""
        icon: list.emptyIcon
        title: list.failure !== "" ? qsTr("Couldn't load this") : list.emptyTitle
        detail: list.failure !== "" ? list.failure : list.emptyDetail
        actionLabel: list.failure !== "" ? qsTr("Try Again") : list.emptyActionLabel
        onAction: list.failure !== "" ? list.reset() : list.emptyAction()
    }
}
