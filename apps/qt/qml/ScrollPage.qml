import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Flickable {
    id: page
    default property alias content: column.data
    property real topPadding: Theme.spacing.extraLarge
    property real gap: 32
    property alias scrollEdges: indicator.edges
    property alias headerInset: indicator.headerInset
    readonly property real controls: Nav.floatingInset

    contentWidth: width
    // Trailing breathing room should never make a short page scroll.
    readonly property real bodyHeight: column.implicitHeight + topPadding
    contentHeight: bodyHeight > height ? bodyHeight + Theme.spacing.large * 2 : bodyHeight
    bottomMargin: controls
    boundsBehavior: Flickable.StopAtBounds
    flickDeceleration: 4000
    maximumFlickVelocity: 6000
    clip: true
    property Wheel wheel: Wheel { flick: page }

    readonly property Item focusItem: Window.activeFocusItem
    onFocusItemChanged: if (Desktop.keyboardNavigation && focusItem) Qt.callLater(showFocus)
    // Focus coming back to the same control, as when a popup closes, must not move the page.
    property Item revealed: null
    function showFocus() {
        if (!visible || !focusItem || focusItem instanceof Flickable)
            return
        let view = focusItem.parent
        while (view && !(view instanceof Flickable && view.contentHeight > view.height))
            view = view.parent
        if (view !== page || focusItem === revealed)
            return
        revealed = focusItem
        if (focusItem instanceof TrackColumn) {
            focusItem.move(focusItem.current)
            return
        }
        const margin = Theme.spacing.large
        const top = focusItem.mapToItem(page, 0, 0).y - margin
        const under = top + focusItem.height + 2 * margin - (height - controls)
        if (top < 0 || under > 0)
            wheel.move(top < 0 ? top : Math.min(top, under), false)
    }

    ScrollBar.vertical: ThemedScrollBar {
        id: indicator
        controlInset: page.controls
        edges.sideInset: edges.barInset ? Theme.spacing.large : 0
    }

    ColumnLayout {
        id: column
        y: page.topPadding
        width: page.width
        spacing: page.gap
    }
}
