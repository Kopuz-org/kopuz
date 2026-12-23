import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Popup {
    id: menu
    readonly property int rowHeight: Math.max(Desktop.touchNavigation ? 52 : 42, Theme.font.normal + 22)
    property var entries: []
    property int current: -1
    property bool counted: false
    onEntriesChanged: current = -1
    onAboutToShow: {
        if (!counted) {
            counted = true
            Nav.openPopups += 1
        }
    }
    onOpened: scroller.forceActiveFocus()
    onClosed: {
        // Destroy delegates before Qt tears down the popup's window.
        entries = []
        if (counted) {
            counted = false
            Nav.openPopups = Math.max(0, Nav.openPopups - 1)
        }
    }
    Component.onDestruction: {
        if (counted) {
            counted = false
            Nav.openPopups = Math.max(0, Nav.openPopups - 1)
        }
    }

    function step(by) {
        if (entries.length === 0)
            return
        let next = current < 0 && by < 0 ? 0 : current
        let found = -1
        for (let tries = 0; tries < entries.length; tries++) {
            next = (next + by + entries.length) % entries.length
            if (!entries[next].divider && !entries[next].disabled) {
                found = next
                break
            }
        }
        if (found < 0)
            return
        current = found
        let top = 0
        for (let i = 0; i < found; i++)
            top += entries[i].divider ? 9 : rowHeight
        const bottom = top + rowHeight
        if (top < scroller.contentY)
            scroller.contentY = top
        else if (bottom > scroller.contentY + scroller.height)
            scroller.contentY = Math.max(0, bottom - scroller.height)
    }

    function run(index) {
        const option = entries[index]
        if (!option || option.divider || option.disabled)
            return
        const action = option.action
        menu.close()
        if (action)
            Qt.callLater(action)
    }

    FontMetrics {
        id: metrics
        font.family: Theme.interfaceFont
        font.pixelSize: Theme.font.normal
    }
    scale: Desktop.uiScale
    width: Math.min(Overlay.overlay ? (Overlay.overlay.width - 2 * margins) / Desktop.uiScale : 440, Desktop.touchNavigation ? 240 : 440,
        Math.max(248, ...entries.map(item => Math.ceil(metrics.advanceWidth(item.label || "")) + 48
            + (item.icon ? 32 : 0) + (item.checked ? 30 : 0) + (item.submenu ? 30 : 0))))
    padding: 8
    modal: false
    focus: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    transformOrigin: Popup.TopLeft

    enter: Transition {
        NumberAnimation { property: "scale"; from: 0.96 * Desktop.uiScale; to: Desktop.uiScale; duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial }
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Theme.anim.effects }
    }
    exit: Transition {
        NumberAnimation { property: "scale"; to: 0.98 * Desktop.uiScale; duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.standardAccel }
        NumberAnimation { property: "opacity"; to: 0; duration: Theme.anim.small }
    }

    background: Rectangle {
        radius: Desktop.gnome && !Theme.material ? Desktop.radius : Theme.rounding.normal
        color: Theme.surfaceContainer
        border.width: 1
        border.color: Theme.alpha(Theme.outlineVariant, 0.6)
    }

    property real maxHeight: Overlay.overlay ? (Overlay.overlay.height - 2 * margins) / Desktop.uiScale : 600
    margins: 8
    height: Math.min(implicitHeight, maxHeight)

    contentItem: Flickable {
        id: scroller
        LayoutMirroring.enabled: Api.rtl
        LayoutMirroring.childrenInherit: true
        implicitHeight: column.implicitHeight
        contentHeight: column.implicitHeight
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        interactive: contentHeight > height
        property Wheel wheel: Wheel { flick: scroller; inPopup: true }
        ScrollBar.vertical: ThemedScrollBar { id: indicator; surface: Theme.surfaceContainer }
        focus: true
        Accessible.role: Accessible.PopupMenu
        Keys.onShortcutOverride: event => event.accepted = [Qt.Key_Up, Qt.Key_Down, Qt.Key_Tab, Qt.Key_Backtab, Qt.Key_Return, Qt.Key_Enter, Qt.Key_Space, Qt.Key_Home, Qt.Key_End, Qt.Key_Left, Qt.Key_Right].indexOf(event.key) >= 0
        Keys.onDownPressed: menu.step(1)
        Keys.onUpPressed: menu.step(-1)
        Keys.onTabPressed: menu.step(1)
        Keys.onBacktabPressed: menu.step(-1)
        Keys.onReturnPressed: menu.run(menu.current)
        Keys.onEnterPressed: menu.run(menu.current)
        Keys.onSpacePressed: menu.run(menu.current)
        Keys.onRightPressed: if (!Api.rtl && menu.current >= 0 && menu.entries[menu.current].submenu) menu.run(menu.current)
        Keys.onLeftPressed: if (Api.rtl && menu.current >= 0 && menu.entries[menu.current].submenu) menu.run(menu.current)
        Keys.onPressed: event => {
            if (event.key === Qt.Key_Home) {
                menu.current = -1
                menu.step(1)
                event.accepted = true
            } else if (event.key === Qt.Key_End) {
                menu.current = 0
                menu.step(-1)
                event.accepted = true
            }
        }

        ColumnLayout {
            id: column
            width: scroller.width
            spacing: 0

            Repeater {
                model: menu.entries
                delegate: Loader {
                    required property var modelData
                    required property int index
                    property int position: index
                    Layout.fillWidth: true
                    sourceComponent: modelData.divider ? divider : entry
                    property var option: modelData
                }
            }
        }
    }

    Component {
        id: divider
        Item {
            implicitHeight: 9
            Rectangle {
                anchors.centerIn: parent
                width: parent.width - 8
                height: 1
                color: Theme.outlineVariant
            }
        }
    }

    Component {
        id: entry
        Item {
            implicitHeight: menu.rowHeight
            opacity: option.disabled ? 0.45 : 1
            Rectangle {
                anchors.fill: parent
                radius: Theme.rounding.small
                border.width: Desktop.keyboardNavigation && menu.current === position ? 2 : 0
                border.color: option.checked ? Theme.m3onSecondaryContainer : Theme.primaryIndicator
                color: option.checked ? Theme.secondaryContainer : menu.current === position ? Theme.alpha(Theme.m3onSurface, 0.1) : "transparent"
                StateLayer {
                    focusable: false
                    disabled: !!option.disabled
                    radius: parent.radius
                    label: option.label || ""
                    role: Accessible.MenuItem
                    onActivated: menu.run(position)
                }
            }
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 12
                spacing: 12
                ServiceIcon {
                    visible: !!option.icon
                    source: option.service || null
                    name: option.icon || ""
                    size: 20
                    color: option.checked ? Theme.m3onSecondaryContainer : option.destructive ? Theme.error : Theme.m3onSurfaceVariant
                }
                AppText {
                    Layout.fillWidth: true
                    text: option.label || ""
                    color: option.checked ? Theme.m3onSecondaryContainer : option.destructive ? Theme.error : Theme.m3onSurface
                    font.pixelSize: Theme.font.normal
                    elide: Text.ElideRight
                }
                Icon {
                    visible: !!option.submenu
                    name: "chevron_right"
                    size: 18
                    color: Theme.m3onSurfaceVariant
                }
                Icon {
                    visible: !!option.checked
                    name: "check"
                    size: 18
                    color: Theme.m3onSecondaryContainer
                }
            }
        }
    }
}
