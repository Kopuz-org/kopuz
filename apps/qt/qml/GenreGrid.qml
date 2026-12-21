import QtQuick
import QtQuick.Controls.Basic as Controls

GridView {
    id: grid
    property string search: ""
    property var genres: []
    property bool loaded: false
    property string failure: ""
    property int serial: 0
    readonly property int stamp: Store.generation("TABLE_TRACKS")
    readonly property var shown: search ? genres.filter(genre => genre.toLowerCase().indexOf(search.toLowerCase()) >= 0) : genres

    onStampChanged: load()
    Component.onCompleted: load()
    function load() {
        const mine = ++serial
        loaded = false
        failure = ""
        Api.call("GetGenres", {}, reply => {
            if (!grid || mine !== grid.serial) return
            grid.genres = (reply.genres || []).filter(genre => genre.trim().length > 0)
            grid.loaded = true
        }, error => {
            if (!grid || mine !== grid.serial) return
            grid.failure = error.message || Api.t("library_read_failed")
            grid.loaded = true
        })
    }

    model: shown
    leftMargin: Theme.spacing.large
    rightMargin: Theme.spacing.large
    readonly property real controls: Nav.floatingInset
    readonly property alias scrollEdges: edgeBar.edges
    bottomMargin: (contentHeight > height ? Theme.spacing.large : 0) + controls
    cellWidth: Math.max(1, Math.floor((width - leftMargin - rightMargin) / Math.max(1, Math.floor((width - leftMargin - rightMargin) / 200))))
    cellHeight: 112
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    property Wheel wheel: Wheel { flick: grid }
    Controls.ScrollBar.vertical: ThemedScrollBar {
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
    Keys.onShortcutOverride: event => event.accepted = Nav.boundary(event) || (event.key === Qt.Key_Left || event.key === Qt.Key_Right || event.key === Qt.Key_Return || event.key === Qt.Key_Enter) && event.modifiers === Qt.NoModifier
    Keys.onReturnPressed: event => Nav.activateRow(currentItem, event.modifiers)
    Keys.onEnterPressed: event => Nav.activateRow(currentItem, event.modifiers)
    Keys.onMenuPressed: Nav.rowMenu(currentItem)
    Keys.onPressed: event => {
        if (Nav.boundary(event)) {
            event.accepted = true
            Nav.jump(grid, event.key === Qt.Key_End)
            return
        }
        if (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier)) {
            event.accepted = true
            Nav.rowMenu(currentItem)
        }
    }

    delegate: Item {
        id: cell
        required property string modelData
        width: grid.cellWidth
        height: grid.cellHeight
        GenreCard {
            anchors.fill: parent
            anchors.margins: Theme.unit
            genre: cell.modelData
        }
    }

    Loading {
        anchors.centerIn: parent
        visible: !grid.loaded && grid.count === 0
    }
    EmptyState {
        anchors.centerIn: parent
        visible: grid.loaded && (grid.count === 0 || !!grid.failure)
        error: !!grid.failure
        icon: "category"
        title: grid.failure ? Api.t("library_read_failed") : Api.t("mac_no_genres")
        detail: grid.failure
        actionLabel: grid.failure ? Api.t("retry") : ""
        onAction: grid.load()
    }
}
