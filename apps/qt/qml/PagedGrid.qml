import QtQuick
import QtQuick.Controls.Basic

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
    property bool done: false
    property string failure: ""
    property string emptyIcon: "note"
    property string emptyTitle: Api.t("catalog_page_empty")
    property string emptyDetail: ""
    property string emptyActionLabel: ""
    signal emptyAction()
    property string lettersCall: ""
    property var letters: []
    property int pendingJump: -1

    model: rows
    clip: true
    leftMargin: Theme.spacing.large
    rightMargin: Theme.spacing.large
    bottomMargin: 24
    cellWidth: UiPrefs.table ? width - leftMargin - rightMargin : Math.floor((width - leftMargin - rightMargin) / Math.max(1, Math.floor((width - leftMargin - rightMargin) / UiPrefs.tileWidth)))
    cellHeight: UiPrefs.table ? (UiPrefs.compact ? 48 : 64) : cellWidth + 54
    boundsBehavior: Flickable.StopAtBounds
    property Wheel wheel: Wheel { flick: grid }
    reuseItems: true
    cacheBuffer: 800
    ScrollBar.vertical: ThemedScrollBar {}

    activeFocusOnTab: true
    keyNavigationEnabled: true
    highlightFollowsCurrentItem: true
    highlightMoveDuration: Theme.anim.small
    highlight: FocusHighlight { view: grid }
    Accessible.role: Accessible.Table
    Keys.onShortcutOverride: event => event.accepted = (event.key === Qt.Key_Left || event.key === Qt.Key_Right || event.key === Qt.Key_Return || event.key === Qt.Key_Enter) && event.modifiers === Qt.NoModifier
    Keys.onReturnPressed: event => Nav.activateRow(currentItem, event.modifiers)
    Keys.onEnterPressed: event => Nav.activateRow(currentItem, event.modifiers)
    Keys.onMenuPressed: Nav.rowMenu(currentItem)
    Keys.onPressed: event => {
        if (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier)) {
            event.accepted = true
            Nav.rowMenu(currentItem)
        }
    }

    onRequestChanged: reset()
    onStampChanged: reset()
    Component.onCompleted: reset()

    function reset() {
        serial += 1
        const mine = serial
        pendingJump = -1
        if (lettersCall)
            Api.call(lettersCall, request.query || {}, reply => {
                if (mine === grid.serial)
                    grid.letters = reply.letters || []
            }, () => {
                if (mine === grid.serial)
                    grid.letters = []
            })
        else
            grid.letters = []
        loading = false
        done = false
        failure = ""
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
            grid.done = true
            grid.failure = ""
            if (got.length === 0)
                grid.total = grid.rows.length
            if (grid.pendingJump >= 0)
                grid.jump(grid.pendingJump)
        }, error => {
            if (!grid || mine !== grid.serial)
                return
            grid.loading = false
            if (grid.rows.length === 0)
                grid.failure = error.message || qsTr("Something went wrong")
            else
                Store.raise(error.message, "NOTICE_LEVEL_ERROR")
        })
    }

    onContentYChanged: {
        if (!loading && contentY + height > contentHeight - 1200)
            more()
    }

    function jump(offset) {
        if (offset < rows.length || (total > 0 && rows.length >= total)) {
            pendingJump = -1
            positionViewAtIndex(Math.min(offset, rows.length - 1), GridView.Beginning)
            return
        }
        pendingJump = offset
        more()
    }

    Column {
        parent: grid
        visible: grid.letters.length > 1
        anchors.right: parent.right
        anchors.rightMargin: 14
        anchors.verticalCenter: parent.verticalCenter
        z: 3
        spacing: 0
        Repeater {
            model: grid.letters
            delegate: AppText {
                required property var modelData
                width: 18
                height: Math.min(20, (grid.height - 24) / Math.max(1, grid.letters.length))
                horizontalAlignment: Text.AlignHCenter
                verticalAlignment: Text.AlignVCenter
                text: modelData.letter
                color: hit.containsMouse ? Theme.primary : Theme.m3onSurfaceVariant
                font.pixelSize: Math.min(Theme.font.small, height - 2)
                font.weight: Font.DemiBold
                MouseArea {
                    id: hit
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: grid.jump(modelData.offset || 0)
                }
            }
        }
    }

    Loading {
        parent: grid
        anchors.centerIn: parent
        size: 36
        visible: grid.loading && grid.rows.length === 0
    }

    EmptyState {
        parent: grid
        anchors.centerIn: parent
        visible: grid.rows.length === 0 && !grid.loading && (grid.done || grid.failure !== "")
        error: grid.failure !== ""
        icon: grid.emptyIcon
        title: grid.failure !== "" ? qsTr("Couldn't load this") : grid.emptyTitle
        detail: grid.failure !== "" ? grid.failure : grid.emptyDetail
        actionLabel: grid.failure !== "" ? qsTr("Try Again") : grid.emptyActionLabel
        onAction: grid.failure !== "" ? grid.reset() : grid.emptyAction()
    }
}
