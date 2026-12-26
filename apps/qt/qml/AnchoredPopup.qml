import QtQuick
import QtQuick.Controls.Basic as Controls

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

    enter: Transition {
        NumberAnimation {
            property: "scale"
            from: (Theme.material ? 0.94 : 0.97) * Desktop.uiScale
            to: Desktop.uiScale
            duration: Theme.anim.fastSpatial
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.curve.fastSpatial
        }
        NumberAnimation {
            property: "opacity"
            from: 0
            to: 1
            duration: Theme.anim.fastEffects
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.curve.fastEffects
        }
    }
    exit: Transition {
        NumberAnimation {
            property: "scale"
            to: 0.97 * Desktop.uiScale
            duration: Theme.anim.fastSpatial
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.curve.standardAccel
        }
        NumberAnimation {
            property: "opacity"
            to: 0
            duration: Theme.anim.fastEffects
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.curve.fastEffects
        }
    }

    background: Rectangle {
        radius: Theme.material ? Theme.corner(16) : Theme.rounding.large
        color: Theme.surfaceContainerHigh
        border.width: 1
        border.color: Theme.alpha(Theme.outlineVariant, Theme.material ? 0.35 : 0.6)
    }

    function show(anchor) {
        parent = anchor
        above = anchor.mapToItem(area, 0, 0).y > area.height / 2
        open()
    }
}
