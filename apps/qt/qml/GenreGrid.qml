import QtQuick
import QtQuick.Controls.Basic as Controls

GridView {
    id: grid
    property string search: ""
    property var genres: []
    readonly property int stamp: Store.generation("TABLE_TRACKS")
    readonly property var shown: search ? genres.filter(genre => genre.toLowerCase().indexOf(search.toLowerCase()) >= 0) : genres

    onStampChanged: load()
    Component.onCompleted: load()
    function load() {
        Api.call("GetGenres", {}, reply => grid.genres = (reply.genres || []).filter(genre => genre.trim().length > 0))
    }

    model: shown
    leftMargin: Theme.spacing.large
    rightMargin: Theme.spacing.large
    readonly property real controls: Nav.floatingInset
    readonly property alias scrollEdges: edgeBar.edges
    bottomMargin: (contentHeight > height ? Theme.spacing.large : 0) + controls
    cellWidth: Math.floor((width - leftMargin - rightMargin) / Math.max(1, Math.floor((width - leftMargin - rightMargin) / 200)))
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

    delegate: Item {
        id: cell
        required property string modelData
        width: grid.cellWidth
        height: grid.cellHeight
        Rectangle {
            id: card
            anchors.fill: parent
            anchors.margins: 6
            radius: area.pressed ? Theme.rounding.normal : Theme.rounding.large
            color: GenreColors.of(cell.modelData)
            Behavior on radius { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
            AppText {
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                anchors.margins: 16
                text: cell.modelData
                color: "white"
                font.pixelSize: Theme.font.title
                font.weight: Font.Bold
                wrapMode: Text.Wrap
                maximumLineCount: 2
                elide: Text.ElideRight
            }
            StateLayer {
                id: area
                radius: card.radius
                color: "white"
                label: cell.modelData
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                onActivated: Nav.open("GenrePage", { genre: cell.modelData })
                onMenuRequested: (x, y) => Nav.menu([
                    { label: Api.t("play"), icon: "play", action: () => Store.play({ genre: { name: cell.modelData } }) },
                    { label: Api.t("shuffle"), icon: "shuffle", action: () => Store.play({ genre: { name: cell.modelData } }, null, true) }
                ], card, x, y)
                onClicked: mouse => {
                    if (mouse.button === Qt.RightButton)
                        Nav.menu([
                            { label: Api.t("play"), icon: "play", action: () => Store.play({ genre: { name: cell.modelData } }) },
                            { label: Api.t("shuffle"), icon: "shuffle", action: () => Store.play({ genre: { name: cell.modelData } }, null, true) }
                        ], card, mouse.x, mouse.y)
                }
            }
        }
    }

    AppText {
        anchors.centerIn: parent
        visible: grid.count === 0
        text: qsTr("No genres")
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.larger
    }
}
