import QtQuick
import QtQuick.Controls.Basic as Controls

Controls.ToolTip {
    id: tip
    property bool shown: false
    visible: shown && text.length > 0 && (Nav.openPopups === 0 || insideOverlay())
    function insideOverlay() {
        for (let item = parent; item; item = item.parent)
            if (item === Controls.Overlay.overlay)
                return true
        return false
    }
    delay: 500
    margins: 6
    horizontalPadding: Theme.material ? 12 : 10
    verticalPadding: 6
    width: Math.min(implicitWidth, 340)
    transformOrigin: Controls.Popup.TopLeft
    onAboutToShow: {
        if (!parent || !Controls.Overlay.overlay)
            return
        const area = parent.mapToItem(Controls.Overlay.overlay, Qt.rect(0, 0, 1, 1))
        const top = area.y
        scale = area.height
        const needed = (implicitHeight + margins * 2) * scale
        y = top < needed ? parent.height + margins : -implicitHeight - margins
    }
    enter: Transition {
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
            property: "opacity"
            to: 0
            duration: Theme.anim.fastEffects
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.curve.fastEffects
        }
    }
    background: Rectangle {
        radius: Theme.material ? Theme.corner(8) : Theme.rounding.small
        color: Theme.inverseSurface
    }
    contentItem: AppText {
        LayoutMirroring.enabled: Api.rtl
        text: tip.text
        color: Theme.inverseOnSurface
        font.pixelSize: Theme.font.smaller
        font.weight: Theme.material ? Font.Medium : Font.Normal
        wrapMode: Text.Wrap
    }
}
