import QtQuick
import QtQuick.Layouts

Row {
    id: header
    required property TrackTable table
    property bool sortable: true
    readonly property var selection: table.selection
    height: visible ? table.end : 0
    Layout.preferredHeight: height
    spacing: table.gap
    visible: !table.stacked
    property string target: ""

    Item {
        width: header.table.lead
        height: parent.height
        IconButton {
            anchors.centerIn: parent
            visible: !!header.selection && (header.table.fixed || !!header.selection.count)
            checked: !!header.selection?.everything
            toggle: true
            size: Theme.spacing.extraLarge
            icon: checked ? "check" : "add"
            tip: Api.t(checked ? "deselect_all_tracks" : "select_all_tracks")
            onClicked: checked ? header.selection.clear() : header.selection.all()
        }
    }

    Repeater {
        id: cells
        model: header.table.columnIds
        delegate: Item {
            id: cell
            required property string modelData
            readonly property string field: modelData
            readonly property bool aligned: field === "durationMs" || field === "plays"
            readonly property bool sorts: header.sortable && header.table.sortable(field)
            readonly property bool sorted: header.table.order === field
            width: header.table.columnWidths[field] || 0
            height: header.height

            StateLayer {
                id: action
                objectName: "sort_" + cell.field
                radius: Theme.material ? Theme.corner(8) : 0
                property real origin: 0
                property bool moved: false
                label: header.table.labels[cell.field]
                acceptedButtons: header.table.fixed ? Qt.LeftButton : Qt.LeftButton | Qt.RightButton
                focusable: cell.sorts
                cursorShape: cell.sorts ? Qt.PointingHandCursor : Qt.ArrowCursor
                onActivated: if (cell.sorts && !moved) header.table.press(cell.field)
                onPressed: mouse => {
                    origin = mouse.x
                    moved = false
                }
                onPositionChanged: mouse => {
                    if (header.table.fixed || !(pressedButtons & Qt.LeftButton) || (!moved && Math.abs(mouse.x - origin) < Theme.spacing.small))
                        return
                    moved = true
                    const x = mapToItem(header, mouse.x, 0).x
                    header.target = ""
                    for (let i = 0; i < cells.count; ++i) {
                        const other = cells.itemAt(i)
                        if (other && x >= other.x && x <= other.x + other.width) {
                            header.target = other.field
                            break
                        }
                    }
                }
                onCanceled: header.target = ""
                onReleased: {
                    if (moved && header.target) {
                        const before = header.target
                        header.target = ""
                        Qt.callLater(header.table.reorder, cell.field, before)
                    }
                    Qt.callLater(() => { if (action) action.moved = false })
                }
                onMenuRequested: (x, y) => {
                    if (!header.table.fixed)
                        Nav.menu(header.table.columnMenu(cell.field), action, x, y)
                }
                Tooltip { text: action.label; shown: action.containsMouse || action.activeFocus }
            }
            AppText {
                anchors.left: parent.left
                anchors.leftMargin: Theme.material ? 4 : 0
                anchors.right: sortMark.left
                anchors.verticalCenter: parent.verticalCenter
                visible: cell.field !== "durationMs"
                horizontalAlignment: cell.aligned ? Text.AlignRight : Text.AlignLeft
                text: action.label
                elide: Text.ElideRight
                font.pixelSize: Theme.font.smaller
                font.weight: Theme.weighted(Theme.material ? (cell.sorted ? Font.DemiBold : Font.Medium) : Font.DemiBold, Theme.font.smaller)
                color: cell.sorted ? Theme.primaryText : Theme.m3onSurfaceVariant
            }
            Icon {
                visible: cell.field === "durationMs"
                anchors.right: sortMark.left
                anchors.verticalCenter: parent.verticalCenter
                name: "timer"
                color: cell.sorted ? Theme.primaryText : Theme.m3onSurfaceVariant
                size: Theme.font.larger
            }
            Icon {
                id: sortMark
                anchors.right: parent.right
                anchors.rightMargin: Theme.material ? 4 : 0
                anchors.verticalCenter: parent.verticalCenter
                visible: cell.sorts && (cell.sorted || action.containsMouse || action.activeFocus)
                name: cell.sorted && header.table.descending ? "arrow_down" : "arrow_up"
                color: cell.sorted ? Theme.primaryText : Theme.m3onSurfaceVariant
                size: visible ? Theme.font.normal : 0
            }
            MouseArea {
                id: grip
                objectName: "resize_" + cell.field
                visible: !header.table.fixed
                width: header.spacing
                height: parent.height
                x: LayoutMirroring.enabled ? -width : cell.width
                hoverEnabled: true
                cursorShape: Qt.SplitHCursor
                property real start: 0
                property real delta: 0
                onPressed: mouse => start = mouse.x
                onPositionChanged: mouse => { if (pressed) delta = mouse.x - start }
                onCanceled: delta = 0
                onReleased: {
                    if (delta)
                        header.table.resize(cell.field, cell.width + (LayoutMirroring.enabled ? -delta : delta))
                    delta = 0
                }
                Rectangle {
                    anchors.verticalCenter: parent.verticalCenter
                    x: parent.width / 2 + grip.delta
                    height: parent.height * (Theme.material ? 0.45 : 0.6)
                    width: Math.max(1, Theme.unit / 4)
                    radius: width / 2
                    color: grip.containsMouse || grip.pressed ? Theme.primaryIndicator : Theme.alpha(Theme.outlineVariant, Theme.material ? 0.65 : 1)
                }
            }
            Rectangle {
                visible: header.target === cell.field
                anchors.left: parent.left
                height: parent.height
                width: Theme.unit / 2
                radius: width / 2
                color: Theme.primaryIndicator
            }
        }
    }
}
