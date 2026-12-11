import QtQuick
import QtQuick.Controls.Basic

/// A grid of tiles read from the daemon a page at a time as it scrolls.
GridView {
    id: grid
    property string call
    property var request: ({})
    property var items: reply => []
    property int stamp: 0
    property int pageSize: 120

    property var rows: []
    property int total: 0
    property bool loading: false
    property int serial: 0

    model: rows
    clip: true
    leftMargin: Theme.spacing.large
    rightMargin: Theme.spacing.large
    bottomMargin: 24
    cellWidth: Math.floor((width - leftMargin - rightMargin) / Math.max(1, Math.floor((width - leftMargin - rightMargin) / 196)))
    cellHeight: cellWidth + 54
    boundsBehavior: Flickable.StopAtBounds
    property Wheel wheel: Wheel { flick: grid }
    reuseItems: true
    cacheBuffer: 800
    ScrollBar.vertical: ScrollBar {}

    onRequestChanged: reset()
    onStampChanged: reset()
    Component.onCompleted: reset()

    function reset() {
        serial += 1
        loading = false
        total = 0
        rows = []
        more()
    }

    function more() {
        if (loading || (total > 0 && rows.length >= total))
            return
        loading = true
        const mine = serial
        const body = Object.assign({}, request, { page: { offset: rows.length, limit: pageSize } })
        Api.call(call, body, reply => {
            if (!grid || mine !== grid.serial)
                return
            const got = grid.items(reply)
            grid.total = reply.total || 0
            const at = grid.contentY
            grid.rows = grid.rows.concat(got)
            grid.contentY = at
            grid.loading = false
            if (got.length === 0)
                grid.total = grid.rows.length
        }, error => {
            if (grid && mine === grid.serial)
                grid.loading = false
            Store.raise(error.message, "NOTICE_LEVEL_ERROR")
        })
    }

    onContentYChanged: {
        if (!loading && contentY + height > contentHeight - 1200)
            more()
    }
}
