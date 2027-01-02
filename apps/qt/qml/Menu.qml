import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Popup {
    id: menu
    readonly property int rowHeight: Math.max(Desktop.touchNavigation ? 52 : (Theme.material ? 44 : 42), Theme.font.normal + 22)
    property var entries: []
    property int current: -1
    property Item anchor: null
    readonly property color selectedInk: Theme.material ? Theme.m3onTertiaryContainer : Theme.m3onSecondaryContainer
    readonly property PopupCount counter: PopupCount { shown: menu.visible }
    onEntriesChanged: current = -1
    onOpened: scroller.forceActiveFocus()
    onAboutToHide: {
        const closedAnchor = anchor
        anchor = null
        if (!pending) {
            if (closedAnchor)
                Nav.noteMenuDismissed(closedAnchor)
            if (Nav.menuAnchor === closedAnchor)
                Nav.menuAnchor = null
        }
    }
    onClosed: {
        entries = []
        flush()
    }
    property var pending: null
    onAboutToShow: flush()
    function flush() {
        const action = pending
        const keep = Nav.menuAnchor
        pending = null
        if (action)
            Qt.callLater(() => {
                action()
                if (!menu.visible && Nav.menuAnchor === keep)
                    Nav.menuAnchor = null
            })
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
        const gap = Theme.material ? 2 : 0
        for (let i = 0; i < found; i++)
            top += (entries[i].divider ? 9 : rowHeight) + gap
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
        pending = option.action || null
        menu.close()
    }

    FontMetrics {
        id: metrics
        font.family: Theme.interfaceFont
        font.pixelSize: menu.labelSize
        font.letterSpacing: Theme.tracking(menu.labelSize, Font.Normal)
    }
    readonly property real labelSize: Theme.material ? Theme.font.larger : Theme.font.normal
    scale: Desktop.uiScale
    width: Math.min(Overlay.overlay ? (Overlay.overlay.width - 2 * margins) / Desktop.uiScale : 440, Desktop.touchNavigation ? 240 : 440,
        Math.max(248, ...entries.map(item => Math.ceil(metrics.advanceWidth(item.label || "")) + 48
            + (item.icon ? 32 : 0) + (item.checked ? 30 : 0) + (item.submenu ? 30 : 0))))
    padding: Theme.material ? 4 : 8
    modal: false
    focus: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    transformOrigin: Popup.TopLeft

    enter: Transition {
        NumberAnimation { property: "scale"; from: (Theme.material ? 0.94 : 0.96) * Desktop.uiScale; to: Desktop.uiScale; duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial }
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Theme.anim.fastEffects; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastEffects }
    }
    exit: Transition {
        NumberAnimation { property: "scale"; to: 0.98 * Desktop.uiScale; duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.standardAccel }
        NumberAnimation { property: "opacity"; to: 0; duration: Theme.anim.fastEffects; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastEffects }
    }

    background: Elevation {
        radius: Desktop.gnome && !Theme.material ? Desktop.radius : Theme.material ? Theme.corner(16) : Theme.rounding.normal
        color: Theme.material ? Theme.surfaceContainerLow : Theme.surfaceContainer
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
        ScrollBar.vertical: ThemedScrollBar { id: indicator; surface: Theme.material ? Theme.surfaceContainerLow : Theme.surfaceContainer }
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
            spacing: Theme.material ? 2 : 0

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
                width: parent.width - (Theme.material ? 24 : 8)
                height: 1
                color: Theme.outlineVariant
            }
        }
    }

    Component {
        id: entry
        Item {
            implicitHeight: menu.rowHeight
            opacity: option.disabled ? 0.38 : 1
            Rectangle {
                anchors.fill: parent
                readonly property bool shaped: option.checked || entryArea.containsMouse || entryArea.pressed || menu.current === position
                readonly property real inner: Theme.corner(shaped ? 12 : 4)
                radius: Theme.material ? inner : Theme.rounding.small
                topLeftRadius: Theme.material && position === 0 ? Theme.corner(12) : radius
                topRightRadius: topLeftRadius
                bottomLeftRadius: Theme.material && position === menu.entries.length - 1 ? Theme.corner(12) : radius
                bottomRightRadius: bottomLeftRadius
                border.width: Desktop.keyboardNavigation && menu.current === position ? 2 : 0
                border.color: option.checked ? menu.selectedInk : Theme.primaryIndicator
                color: option.checked ? (Theme.material ? Theme.tertiaryContainer : Theme.secondaryContainer) : menu.current === position ? Theme.alpha(Theme.m3onSurface, 0.1) : "transparent"
                Behavior on radius {
                    NumberAnimation {
                        duration: Theme.anim.fastSpatial
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.fastSpatial
                    }
                }
                Behavior on color {
                    ColorAnimation {
                        duration: Theme.anim.effects
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.effects
                    }
                }
                StateLayer {
                    id: entryArea
                    focusable: false
                    disabled: !!option.disabled
                    radius: parent.radius
                    color: option.checked ? menu.selectedInk : Theme.m3onSurface
                    label: option.label || ""
                    role: Accessible.MenuItem
                    onActivated: menu.run(position)
                }
            }
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: Theme.material ? 16 : 12
                anchors.rightMargin: Theme.material ? 16 : 12
                spacing: 12
                ServiceIcon {
                    visible: !!option.icon
                    source: option.service || null
                    name: option.icon || ""
                    size: 20
                    color: option.checked ? menu.selectedInk : option.destructive ? Theme.error : Theme.m3onSurfaceVariant
                }
                AppText {
                    Layout.fillWidth: true
                    text: option.label || ""
                    color: option.checked ? menu.selectedInk : option.destructive ? Theme.error : Theme.m3onSurface
                    font.pixelSize: menu.labelSize
                    elide: Text.ElideRight
                }
                Icon {
                    visible: !!option.submenu
                    name: "chevron_right"
                    size: Theme.material ? 20 : 18
                    color: option.checked ? menu.selectedInk : Theme.m3onSurfaceVariant
                }
                Icon {
                    visible: !!option.checked
                    name: "check"
                    size: Theme.material ? 20 : 18
                    color: menu.selectedInk
                }
            }
        }
    }
}
