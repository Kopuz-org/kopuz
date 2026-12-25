import QtQuick
import QtQuick.Controls.Basic as Controls

// The button that opens it also closes it, so a press there must not close it first.
Controls.Popup {
    id: popup
    property real wanted
    property bool above: false
    readonly property Item area: Controls.Overlay.overlay
    readonly property PopupCount counter: PopupCount { shown: popup.visible }
    focus: true
    closePolicy: Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutsideParent
    margins: Theme.spacing.normal + (parent?.Window.window?.shadowMargin || 0)
    x: parent && !Api.rtl ? parent.width - width : 0
    y: !parent ? 0 : above ? -height - Theme.unit : parent.height + Theme.unit
    width: Math.min(wanted, Math.max(0, ((area?.width || 0) - 2 * margins) / Desktop.uiScale))
    height: Math.min(implicitHeight, Math.max(0, ((area?.height || 0) - 2 * margins) / Desktop.uiScale))
    scale: Desktop.uiScale
    transformOrigin: Controls.Popup.TopLeft
    background: Rectangle { radius: Theme.rounding.large; color: Theme.surfaceContainerHigh }
    function show(anchor) {
        parent = anchor
        above = anchor.mapToItem(area, 0, 0).y > area.height / 2
        open()
    }
}
