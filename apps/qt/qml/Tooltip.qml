import QtQuick
import QtQuick.Controls.Basic as Controls

Controls.ToolTip {
    id: tip
    property bool shown: false
    visible: shown && text.length > 0
    delay: 500
    margins: 6
    horizontalPadding: 10
    verticalPadding: 6
    width: Math.min(implicitWidth, 340)
    onAboutToShow: {
        if (!parent || !Controls.Overlay.overlay)
            return
        const top = parent.mapToItem(Controls.Overlay.overlay, 0, 0).y
        const needed = implicitHeight + margins * 2
        y = top < needed ? parent.height + margins : -implicitHeight - margins
    }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Theme.anim.small } }
    exit: Transition { NumberAnimation { property: "opacity"; to: 0; duration: Theme.anim.small } }
    background: Rectangle {
        radius: Theme.rounding.small
        color: Theme.inverseSurface
    }
    contentItem: AppText {
        text: tip.text
        color: Theme.inverseOnSurface
        font.pixelSize: Theme.font.smaller
        wrapMode: Text.Wrap
    }
}
