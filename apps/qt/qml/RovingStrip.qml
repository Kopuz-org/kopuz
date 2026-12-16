pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: strip
    required property var model
    required property Component delegate
    property bool vertical: false
    property Flickable viewport: null
    readonly property int count: items.count
    property int current: -1
    implicitWidth: grid.implicitWidth
    implicitHeight: grid.implicitHeight
    activeFocusOnTab: count > 0
    Accessible.role: Accessible.PageTabList
    function move(index) {
        if (!count) return
        current = (index + count) % count
        const row = items.itemAt(current)
        if (!row) return
        row.focusTarget.forceActiveFocus(Qt.TabFocusReason)
        if (viewport) {
            const y = row.mapToItem(viewport.contentItem, 0, 0).y
            viewport.contentY = Math.max(y + row.height - viewport.height, Math.min(viewport.contentY, y))
        }
    }
    function step(event) {
        if (event.modifiers !== Qt.NoModifier) return 0
        if (vertical) return event.key === Qt.Key_Up ? -1 : event.key === Qt.Key_Down ? 1 : 0
        const dir = LayoutMirroring.enabled ? -1 : 1
        return event.key === Qt.Key_Left ? -dir : event.key === Qt.Key_Right ? dir : 0
    }
    onActiveFocusChanged: if (activeFocus) {
        const selected = model.findIndex(item => Nav.selected(item.id))
        move(current >= 0 && current < count ? current : Math.max(0, selected))
    }
    Keys.onShortcutOverride: event => event.accepted = !!step(event)
    Keys.onPressed: event => {
        if (event.modifiers === Qt.NoModifier && (event.key === Qt.Key_Home || event.key === Qt.Key_End)) {
            event.accepted = true
            move(event.key === Qt.Key_Home ? 0 : count - 1)
            return
        }
        if (!step(event)) return
        event.accepted = true
        move(current + step(event))
    }
    Grid {
        id: grid
        width: strip.width
        columns: strip.vertical ? 1 : Math.max(1, strip.count)
        spacing: Theme.unit / 2
        Repeater {
            id: items
            model: strip.model
            delegate: strip.delegate
        }
    }
}
