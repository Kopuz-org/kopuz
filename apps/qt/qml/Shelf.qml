import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

ColumnLayout {
    id: shelf
    property string title
    property bool waiting: false
    property bool lead: false
    property bool alwaysArrows: false
    property bool fadeEdges: true
    property bool scrollBar: true
    // Measured after the layout pass. The arrows sit in the layout that sizes the list.
    property bool overflows: false
    function measure() {
        overflows = list.contentWidth + list.leftMargin + list.rightMargin > list.width
    }
    property var positions: null
    property string positionKey
    function restorePosition() {
        if (positions && positionKey && list.count && list.width > 0) {
            list.forceLayout()
            const offset = positions.get(positionKey) || 0
            list.contentX = list.wheel.clamp(start + direction * offset)
        }
    }
    property Timer restore: Timer {
        interval: 0
        onTriggered: shelf.restorePosition()
    }
    onPositionKeyChanged: if (positionKey) restore.restart()
    property string strapline
    property alias model: list.model
    property alias delegate: list.delegate
    property real tileWidth: 176
    property alias actions: actions.data
    readonly property alias viewport: list
    readonly property real pageWidth: Math.max(0, list.width - list.leftMargin - list.rightMargin)
    readonly property real pageStep: pageWidth + list.spacing
    readonly property bool reversed: list.effectiveLayoutDirection === Qt.RightToLeft
    readonly property int direction: reversed ? -1 : 1
    onReversedChanged: Qt.callLater(() => {
        list.forceLayout()
        list.contentX = start
    })
    readonly property real start: reversed ? list.wheel.highest : list.wheel.lowest
    readonly property real offset: direction * (list.contentX - start)
    readonly property int currentPage: Math.max(0, Math.round(offset / pageStep))

    spacing: 12

    property var more: null
    property real rowHeight: tileWidth + Theme.spacing.extraLarge * 2
    function step(delta) {
        list.wheel.move(direction * delta * pageStep, true)
    }

    function showPage(index) {
        list.wheel.move(start + direction * index * pageStep - list.contentX, false)
    }

    RowLayout {
        Layout.fillWidth: true
        Layout.minimumHeight: Theme.toolbarButton
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: shelf.title.length > 0 || !!shelf.more || back.visible
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 0
            AppText {
                Layout.fillWidth: true
                visible: shelf.strapline.length > 0
                text: shelf.strapline.toUpperCase()
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.smaller
                font.weight: Theme.weighted(Font.DemiBold, Theme.font.smaller)
                elide: Text.ElideRight
            }
            AppText {
                Layout.fillWidth: true
                text: shelf.title
                color: Theme.m3onSurface
                font.pixelSize: shelf.lead ? Theme.font.headline : Theme.font.title
                font.weight: Theme.weighted(Theme.material ? Font.ExtraBold : Font.Bold, shelf.lead ? Theme.font.headline : Theme.font.title)
                elide: Text.ElideRight
            }
        }
        RowLayout { id: actions; visible: children.length > 0 }
        TextButton {
            visible: !!shelf.more
            text: Api.t("discover_show_all")
            kind: Theme.material ? "tonal" : "text"
            onClicked: shelf.more()
        }
        IconButton {
            id: back
            objectName: "shelfBack"
            visible: shelf.alwaysArrows || shelf.overflows
            disabled: shelf.reversed ? list.atXEnd : list.atXBeginning
            icon: "chevron_left"
            kind: Theme.material ? "tonal" : "standard"
            tip: Api.t("discover_scroll_back")
            onClicked: shelf.step(-1)
        }
        IconButton {
            objectName: "shelfForward"
            visible: back.visible
            disabled: shelf.reversed ? list.atXBeginning : list.atXEnd
            icon: "chevron_right"
            kind: Theme.material ? "tonal" : "standard"
            tip: Api.t("discover_scroll_forward")
            onClicked: shelf.step(1)
        }
    }

    Item {
        Layout.fillWidth: true
        Layout.preferredHeight: shelf.rowHeight
        ListView {
            id: list
            objectName: "shelfViewport"
            enabled: !shelf.waiting
            opacity: shelf.waiting ? 0 : 1
            Behavior on opacity { NumberAnimation { duration: Theme.anim.effects } }
            anchors.fill: parent
            orientation: ListView.Horizontal
            Controls.ScrollBar.horizontal: ThemedScrollBar {
                fadeEdges: shelf.fadeEdges
                policy: shelf.scrollBar ? Controls.ScrollBar.AsNeeded : Controls.ScrollBar.AlwaysOff
            }
            spacing: 18
            leftMargin: Theme.spacing.extraLarge
            rightMargin: Theme.spacing.extraLarge
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            property Wheel wheel: Wheel { flick: list; horizontal: true }
            onModelChanged: if (shelf.positionKey) shelf.restore.restart()
            onWidthChanged: Qt.callLater(shelf.measure)
            onContentWidthChanged: Qt.callLater(shelf.measure)
            onContentXChanged: {
                if (shelf.positions && shelf.positionKey && !shelf.restore.running && count && contentWidth > 0)
                    shelf.positions.set(shelf.positionKey, shelf.direction * (contentX - shelf.start))
            }
            activeFocusOnTab: count > 0 && !!Nav.rowTarget(currentItem)
            keyNavigationEnabled: activeFocusOnTab
            highlightMoveDuration: Theme.anim.small
            highlight: FocusHighlight { view: list }
            Accessible.role: Accessible.List
            Accessible.name: shelf.title
            Keys.onShortcutOverride: event => event.accepted = Nav.boundary(event) || Nav.plain(event) &&
                [Qt.Key_Left, Qt.Key_Right, Qt.Key_Return, Qt.Key_Enter].includes(event.key)
            Keys.onReturnPressed: event => Nav.activateRow(currentItem, event.modifiers)
            Keys.onEnterPressed: event => Nav.activateRow(currentItem, event.modifiers)
            Keys.onMenuPressed: Nav.rowMenu(currentItem)
            Keys.onPressed: event => {
                if (Nav.boundary(event)) {
                    event.accepted = true
                    Nav.jump(list, event.key === Qt.Key_End)
                    return
                }
                if (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier)) {
                    event.accepted = true
                    Nav.rowMenu(currentItem)
                }
            }
            onActiveFocusChanged: {
                if (!activeFocus || !count) return
                positionViewAtIndex(currentIndex, ListView.Contain)
                const outer = wheel.enclosing
                if (outer) {
                    const y = shelf.mapToItem(outer.flick, 0, 0).y
                    const bottom = y + shelf.height - outer.flick.height + Theme.spacing.normal
                    if (y < 0 || bottom > 0)
                        outer.move(y < 0 ? y - Theme.spacing.normal : bottom, true)
                }
            }
            cacheBuffer: 400
        }

        Row {
            id: loading
            anchors.left: parent.left
            anchors.leftMargin: list.leftMargin
            anchors.top: parent.top
            spacing: list.spacing
            visible: shelf.waiting || list.opacity < 1
            opacity: 1 - list.opacity
            Accessible.role: Accessible.ProgressBar
            Accessible.name: Api.t("discover_more_loading")
            Repeater {
                model: loading.visible ? Math.max(0, Math.floor((shelf.pageWidth + list.spacing) / (shelf.tileWidth + list.spacing))) : 0
                delegate: Rectangle {
                    width: shelf.tileWidth
                    height: width
                    color: Theme.surfaceContainerHigh
                    radius: Theme.material ? Theme.corner(20) : Theme.rounding.normal
                    SequentialAnimation on opacity {
                        running: loading.visible && Theme.spatial
                        loops: Animation.Infinite
                        NumberAnimation { from: 1; to: 0.5; duration: Theme.anim.large * 2; easing.type: Easing.InOutSine }
                        NumberAnimation { from: 0.5; to: 1; duration: Theme.anim.large * 2; easing.type: Easing.InOutSine }
                    }
                }
            }
        }
    }
}
