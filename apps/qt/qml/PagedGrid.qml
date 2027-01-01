import QtQuick
import QtQuick.Controls.Basic

GridView {
    id: grid
    property string call
    property string facet
    readonly property var layout: UiPrefs.values.facets[facet] || ({})
    readonly property bool asRow: ((!UiPrefs.locked("view") && layout.view) || UiPrefs.values.view) === "table"
    readonly property string tileSize: (!UiPrefs.locked("tileSize") && layout.tileSize) || UiPrefs.values.tileSize
    readonly property real tileWidth: (tileSize === "small" ? 140 : tileSize === "large" ? 240 : 180) + Theme.spacing.large
    readonly property bool stale: !done && loading && rows.length > 0
    enabled: !stale
    opacity: stale ? 0.55 : 1
    property var localRows: null
    property Selection selection: Selection {
        active: grid.visible
        rows: grid.rows
        total: grid.total
        fetchAll: grid.call ? (done, fail) => Api.all(grid.call, grid.request,
            grid.items, done, fail) : null
        expand: grid.expand
        singleMenu: item => grid.facet === "albums" ? Nav.albumMenu(item)
            : grid.facet === "artists" ? Nav.artistMenu(item) : item.folder ? Nav.folderMenu(item) : Nav.playlistMenu(item)
        onCursor: index => {
            grid.forceActiveFocus()
            grid.currentIndex = index
        }
    }

    function expand(items, done, fail) {
        if (facet === "playlists") {
            const keys = []
            for (const item of items)
                for (const key of item.trackKeys || [])
                    keys.push(key)
            Api.call("GetTracksByKeys", { keys }, reply => {
                const byKey = new Map((reply.items || []).map(track => [track.key, track]))
                done(keys.map(key => byKey.get(key)).filter(Boolean))
            }, fail)
            return
        }
        const albums = facet === "albums"
        const tracks = []
        const mine = selection.revision
        function read(i) {
            if (!grid || mine !== grid.selection.revision)
                return
            if (i === items.length) {
                done(tracks)
                return
            }
            Api.all(albums ? "GetAlbumTracks" : "GetArtistTracks",
                albums ? { id: items[i].id } : { key: items[i].key },
                reply => reply.items || [], rows => {
                    for (const track of rows)
                        tracks.push(track)
                    read(i + 1)
                }, fail)
        }
        read(0)
    }

    property var request: ({})
    property var items: reply => []
    property int stamp: 0
    property int pageSize: 120

    property var rows: []
    property int total: 0
    property bool loading: false
    property bool seekingEnd: false
    onActiveFocusChanged: if (!activeFocus) seekingEnd = false
    onMovementStarted: seekingEnd = false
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
    readonly property real gutter: letters.length > 1 ? Theme.spacing.larger : 0
    leftMargin: Theme.spacing.large + (Api.rtl ? gutter : 0)
    rightMargin: Theme.spacing.large + (Api.rtl ? 0 : gutter)
    readonly property real controls: Nav.floatingInset
    readonly property alias scrollEdges: edgeBar.edges
    bottomMargin: (contentHeight > height ? Theme.spacing.large : 0) + controls
    cellWidth: Math.max(1, asRow ? width - leftMargin - rightMargin : Math.floor((width - leftMargin - rightMargin) / Math.max(1, Math.floor((width - leftMargin - rightMargin) / grid.tileWidth))))
    cellHeight: asRow ? (UiPrefs.compact ? 48 : 64) : cellWidth + 54
    boundsBehavior: Flickable.StopAtBounds
    property Wheel wheel: Wheel { flick: grid }
    reuseItems: true
    cacheBuffer: 800
    ScrollBar.vertical: ThemedScrollBar {
        id: edgeBar
        controlInset: grid.controls
        sideInset: grid.leftMargin
    }

    activeFocusOnTab: true
    keyNavigationEnabled: true
    highlightFollowsCurrentItem: true
    highlightMoveDuration: Theme.anim.small
    highlight: FocusHighlight { view: grid }
    Accessible.role: Accessible.Table
    property string typed: ""
    Timer { id: typing; interval: 900; onTriggered: grid.typed = "" }
    function printable(event) {
        return !(event.modifiers & (Qt.ControlModifier | Qt.MetaModifier | Qt.AltModifier))
            && event.text.length === 1 && !!event.text.trim()
    }
    function activate(modifiers) {
        if (selection.count)
            selection.click(currentIndex, modifiers)
        else
            Nav.activateRow(currentItem, modifiers)
    }
    Keys.onShortcutOverride: event => event.accepted = Nav.boundary(event) || printable(event) || (event.key === Qt.Key_Left || event.key === Qt.Key_Right || event.key === Qt.Key_Return || event.key === Qt.Key_Enter) && Nav.plain(event)
    Keys.onReturnPressed: event => grid.activate(event.modifiers)
    Keys.onEnterPressed: event => grid.activate(event.modifiers)
    Keys.onMenuPressed: Nav.rowMenu(currentItem)
    Keys.onPressed: event => {
        if (Nav.boundary(event)) {
            event.accepted = true
            grid.pendingJump = -1
            Nav.jumpPaged(grid, event.key === Qt.Key_End)
            return
        }
        if (printable(event)) {
            event.accepted = true
            typed += event.text.toLowerCase()
            typing.restart()
            const index = rows.findIndex(item => (item.title || item.name || "").toLowerCase().startsWith(typed))
            if (index >= 0) {
                currentIndex = index
                positionViewAtIndex(index, GridView.Contain)
            }
        } else if (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier)) {
            event.accepted = true
            Nav.rowMenu(currentItem)
        }
    }

    property bool dirty: false
    onRequestChanged: reset()
    onLocalRowsChanged: reset(true)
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
        held = refresh ? rows.length : 0
        seekingEnd = false
        if (!refresh)
            selection.clear()
        if (!call) {
            rows = localRows || []
            total = rows.length
            selection.retain()
            return
        }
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
        more()
    }

    function more() {
        if (!call || loading || (total > 0 && rows.length >= total))
            return
        loading = true
        const mine = serial
        const body = Object.assign({}, request, { page: { offset: done ? rows.length : 0, limit: done ? pageSize : Math.max(pageSize, held) } })
        Api.call(call, body, reply => {
            if (!grid || mine !== grid.serial)
                return
            const got = grid.items(reply)
            grid.total = reply.total || 0
            const at = grid.contentY - grid.originY
            grid.rows = grid.done ? grid.rows.concat(got) : got
            if (grid.done || grid.held)
                grid.contentY = grid.wheel.clamp(grid.originY + at)
            else
                grid.positionViewAtBeginning()
            grid.held = 0
            grid.loading = false
            grid.done = true
            grid.failure = ""
            if (got.length === 0)
                grid.total = grid.rows.length
            grid.selection.retain()
            if (grid.seekingEnd)
                Nav.jumpPaged(grid, true)
            else if (grid.pendingJump >= 0)
                grid.jump(grid.pendingJump)
        }, error => {
            if (!grid || mine !== grid.serial)
                return
            grid.loading = false
            grid.seekingEnd = false
            if (!grid.done)
                grid.rows = []
            if (grid.rows.length === 0)
                grid.failure = error.message || Api.t("qt_error")
            else
                Store.raise(error.message, "NOTICE_LEVEL_ERROR")
        })
    }

    onContentYChanged: {
        if (!loading && contentY + height > originY + contentHeight - 1200)
            more()
    }

    function jump(offset) {
        seekingEnd = false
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
        anchors.rightMargin: edgeBar.width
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
                color: hit.containsMouse ? Theme.primaryText : Theme.m3onSurfaceVariant
                font.pixelSize: Math.min(Theme.font.small, height - 2)
                font.weight: Theme.weighted(Font.DemiBold, Math.min(Theme.font.small, height - 2))
                Accessible.role: Accessible.Button
                Accessible.name: text
                Accessible.onPressAction: grid.jump(modelData.offset || 0)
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

    LoadingBands {
        parent: grid
        x: grid.leftMargin
        width: grid.width - grid.leftMargin - grid.rightMargin
        tiles: !grid.asRow
        rows: tiles ? 3 : 14
        round: grid.facet === "artists"
        visible: grid.loading && grid.rows.length === 0
    }

    EmptyState {
        parent: grid
        anchors.centerIn: parent
        visible: grid.rows.length === 0 && !grid.loading && (grid.done || grid.failure !== "")
        error: grid.failure !== ""
        icon: grid.emptyIcon
        title: grid.failure !== "" ? Api.t("settings_read_failed") : grid.emptyTitle
        detail: grid.failure !== "" ? grid.failure : grid.emptyDetail
        actionLabel: grid.failure !== "" ? Api.t("update_retry") : grid.emptyActionLabel
        onAction: grid.failure !== "" ? (grid.call ? grid.reset() : Store.loadPlaylists()) : grid.emptyAction()
    }
}
