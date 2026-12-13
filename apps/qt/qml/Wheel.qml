import QtQuick

MouseArea {
    id: wheel
    required property Flickable flick
    property bool horizontal: false
    property real step: 110

    anchors.fill: parent
    acceptedButtons: Qt.NoButton
    z: -1
    Component.onCompleted: {
        parent = flick
        flick.interactive = false
    }

    readonly property real lowest: horizontal ? flick.originX - flick.leftMargin : flick.originY - flick.topMargin
    readonly property real highest: Math.max(lowest, horizontal
        ? flick.originX + flick.contentWidth + flick.rightMargin - flick.width
        : flick.originY + flick.contentHeight + flick.bottomMargin - flick.height)

    function clamp(value) {
        return Math.max(lowest, Math.min(highest, value))
    }

    NumberAnimation {
        id: glide
        target: wheel.flick
        property: wheel.horizontal ? "contentX" : "contentY"
        duration: Theme.still ? 0 : 180
        easing.type: Easing.OutCubic
    }

    onWheel: event => {
        const ax = event.angleDelta.x
        const ay = event.angleDelta.y
        const px = event.pixelDelta.x
        const py = event.pixelDelta.y
        const across = Math.abs(px || ax) > Math.abs(py || ay)
        if (across !== horizontal) {
            event.accepted = false
            return
        }
        const pixels = horizontal ? px : py
        const angle = horizontal ? ax : ay
        const now = horizontal ? flick.contentX : flick.contentY
        // Wayland gives a mouse wheel a few pixels per notch too; only a touchpad scrolls in phases.
        const touchpad = event.phase !== Qt.NoScrollPhase
        if (pixels !== 0 && (touchpad || angle === 0)) {
            glide.stop()
            const next = clamp(now - pixels)
            if (horizontal)
                flick.contentX = next
            else
                flick.contentY = next
        } else if (angle !== 0) {
            const from = glide.running ? glide.to : now
            glide.stop()
            glide.to = clamp(from - angle / 120 * step)
            glide.start()
        }
        event.accepted = true
    }
}
