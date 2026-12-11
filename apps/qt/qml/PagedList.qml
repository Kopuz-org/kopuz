import QtQuick
import QtQuick.Controls.Basic

/// A long list read from the daemon a page at a time as it scrolls, so a library of tens of
/// thousands of songs opens at once.
ListView {
    id: list
    property string call
    property var request: ({})
    property var items: reply => []
    property int stamp: 0
    property int pageSize: 200

    property var rows: []
    property int total: 0
    property bool loading: false
    property int serial: 0

    model: rows
    clip: true
    bottomMargin: 24
    boundsBehavior: Flickable.StopAtBounds
    property Wheel wheel: Wheel { flick: list }
    reuseItems: true
    cacheBuffer: 600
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
            if (!list || mine !== list.serial)
                return
            const got = list.items(reply)
            list.total = reply.total || 0
            const at = list.contentY
            list.rows = list.rows.concat(got)
            list.contentY = at
            list.loading = false
            if (got.length === 0)
                list.total = list.rows.length
        }, error => {
            if (list && mine === list.serial)
                list.loading = false
            Store.raise(error.message, "NOTICE_LEVEL_ERROR")
        })
    }

    onContentYChanged: {
        if (!loading && contentY + height > contentHeight - 1200)
            more()
    }
}
