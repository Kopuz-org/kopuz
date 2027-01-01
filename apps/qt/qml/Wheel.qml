import QtQuick
import QtQuick.Controls.Basic as Controls

MouseArea {
    id: wheel
    required property Flickable flick
    property bool horizontal: false
    property bool inPopup: false
    function insideOverlay() {
        const overlay = Controls.Overlay.overlay
        if (!overlay)
            return false
        for (let item = flick; item; item = item.parent)
            if (item === overlay)
                return true
        return false
    }
    readonly property real step: Math.max(120, metrics.lineSpacing * Math.max(3, Application.styleHints.wheelScrollLines) * 2.5)
    readonly property Wheel enclosing: {
        if (horizontal) {
            for (let item = flick.parent; item; item = item.parent)
                if (item instanceof ScrollPage)
                    return (item as ScrollPage).wheel
        }
        return null
    }
    readonly property bool reversed: horizontal && flick.effectiveLayoutDirection === Qt.RightToLeft
    readonly property real head: horizontal ? flick.originX - flick.leftMargin : flick.originY - flick.topMargin
    readonly property real tail: horizontal
        ? flick.originX + flick.contentWidth + flick.rightMargin - flick.width
        : flick.originY + flick.contentHeight + flick.bottomMargin - flick.height
    // Content shorter than the view rests against the side reading starts from.
    readonly property real lowest: reversed ? Math.min(head, tail) : head
    readonly property real highest: reversed ? tail : Math.max(head, tail)

    onHighestChanged: {
        if (horizontal)
            return
        if (glide.running) {
            if (glide.to > highest) {
                glide.stop()
                if (flick.contentY > highest)
                    flick.contentY = highest
                else if (highest > flick.contentY) {
                    glide.to = highest
                    glide.start()
                }
            }
        } else if (!flick.moving && flick.contentY > highest + 0.5) {
            flick.contentY = highest
        }
    }

    anchors.fill: parent
    acceptedButtons: Qt.NoButton
    z: -1
    Component.onCompleted: {
        parent = flick
        flick.interactive = Qt.binding(() => Desktop.touchNavigation && (wheel.inPopup || Nav.openPopups === 0 || wheel.insideOverlay()))
    }
    // Qt 6.11 can crash connecting a Connections handler if garbage collection runs meanwhile.
    readonly property bool flicking: flick.moving
    onFlickingChanged: if (flicking) glide.stop()

    FontMetrics { id: metrics; font: Application.font }

    function clamp(value) {
        return Math.max(lowest, Math.min(highest, value))
    }

    NumberAnimation {
        id: glide
        target: wheel.flick
        property: wheel.horizontal ? "contentX" : "contentY"
        duration: Theme.spatial ? Math.min(Theme.anim.normal, 120) : 0
        easing.type: Easing.OutCubic
        onStopped: {
            if (!wheel.horizontal && !wheel.flick.moving && wheel.flick.contentY > wheel.highest + 0.5)
                wheel.flick.contentY = wheel.highest
        }
    }

    function move(delta, smooth) {
        const now = horizontal ? flick.contentX : flick.contentY
        const base = smooth && glide.running ? glide.to : now
        glide.stop()
        const target = clamp(base + delta)
        if (smooth && Theme.spatial) {
            glide.to = target
            glide.start()
        } else if (horizontal)
            flick.contentX = target
        else
            flick.contentY = target
    }

    // The pointer can pass from one shelf to another while the page is moving.
    // Keep the gesture's axis on the enclosing page until native momentum ends.
    property int axis: 0
    property Timer release: Timer {
        interval: 180
        onTriggered: wheel.axis = 0
    }

    function owns(event) {
        return event.phase !== Qt.ScrollMomentum && event.phase !== Qt.ScrollEnd || Nav.scroller === (enclosing || wheel)
    }
    function scrolls(event) {
        return (event.pixelDelta.y || event.angleDelta.y) && owns(event) && (Nav.openPopups === 0 || inPopup || insideOverlay())
    }
    onWheel: event => route(event)
    function route(event) {
        if (Nav.openPopups > 0 && !inPopup && !insideOverlay()) {
            glide.stop()
            event.accepted = true
            return
        }
        const owner = enclosing || wheel
        const phased = event.phase !== Qt.NoScrollPhase
        if (!owns(event)) {
            // The gesture began in a view that has since closed or been covered.
            event.accepted = true
            return
        }
        Nav.scroller = owner
        const pixels = (event.pixelDelta.x || event.pixelDelta.y)
            && (phased || !event.angleDelta.x && !event.angleDelta.y
                || event.device?.type === PointerDevice.TouchPad)
        const delta = pixels ? event.pixelDelta : event.angleDelta
        const shifted = !!(event.modifiers & Qt.ShiftModifier)
        const gesture = phased || pixels
        if (!gesture || event.phase === Qt.ScrollBegin)
            owner.axis = 0
        const across = shifted || Math.abs(delta.x) > Math.abs(delta.y)
        if (!owner.axis && (delta.x || delta.y))
            owner.axis = across ? 1 : 2
        const lateral = owner.axis === 1
        const target = lateral ? (horizontal ? wheel : null) : owner
        const distance = lateral && (!shifted || delta.x) ? delta.x
            : shifted && horizontal && LayoutMirroring.enabled ? -delta.y : delta.y
        if (target && target.horizontal === lateral && distance)
            target.move(pixels ? -distance : -distance * target.step / 120, !pixels && !phased)
        if (gesture && event.phase !== Qt.ScrollEnd)
            owner.release.restart()
        else
            owner.axis = 0
        event.accepted = !!target && target.horizontal === lateral
    }
}
