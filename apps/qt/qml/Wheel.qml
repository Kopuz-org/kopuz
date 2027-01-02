import QtQuick
import QtQuick.Controls.Basic as Controls

MouseArea {
    id: wheel
    required property Flickable flick
    property bool horizontal: false
    property bool inPopup: false
    property bool wayland: Qt.platform.pluginName.startsWith("wayland")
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

    property bool coasting: false
    property var samples: []
    property bool sawMomentum: false
    property double lastWheelAt: 0
    property int wheelDir: 0
    property int wheelBurst: 0
    readonly property int wheelDuration: Theme.spatial ? Math.min(Theme.anim.normal, 150) : 0

    NumberAnimation {
        id: glide
        target: wheel.flick
        property: wheel.horizontal ? "contentX" : "contentY"
        duration: wheel.wheelDuration
        easing.type: Easing.OutCubic
        onStopped: {
            wheel.coasting = false
            if (!wheel.horizontal && !wheel.flick.moving && wheel.flick.contentY > wheel.highest + 0.5)
                wheel.flick.contentY = wheel.highest
        }
    }

    function stopGlide() {
        coasting = false
        glide.stop()
    }

    function move(delta, smooth, durationOverride = 0) {
        const now = horizontal ? flick.contentX : flick.contentY
        const sameDir = (glide.to - now) * delta > 0
        const base = smooth && glide.running && !coasting && sameDir ? glide.to : now
        coasting = false
        glide.stop()
        const target = clamp(base + delta)
        if (smooth && Theme.spatial) {
            glide.duration = durationOverride > 0 ? durationOverride : wheelDuration
            glide.to = target
            glide.start()
        } else if (horizontal)
            flick.contentX = target
        else
            flick.contentY = target
    }

    function recordSample(delta, now) {
        const cutoff = now - 120
        let keep = 0
        while (keep < samples.length && samples[keep].t < cutoff)
            ++keep
        if (keep > 0)
            samples = samples.slice(keep)
        samples.push({ t: now, d: delta })
    }

    // Wayland touchpads end gestures with ScrollEnd and no ScrollMomentum; coast from recent swipe velocity.
    function coast(now) {
        const recent = samples.filter(sample => now - sample.t <= 120)
        samples = []
        if (!Theme.spatial || Qt.platform.os === "osx" || recent.length < 2)
            return
        if (now - recent[recent.length - 1].t > 70)
            return
        let sum = 0
        for (const sample of recent)
            sum += sample.d
        const span = Math.max(25, now - recent[0].t)
        let velocity = (sum / span) * 1000
        if (Math.abs(velocity) < 160)
            return
        const maxVelocity = 5500
        velocity = Math.max(-maxVelocity, Math.min(maxVelocity, velocity))
        // OutCubic starts at slope 3 * distance / duration, so distance = v * t / 3 keeps release speed continuous.
        const decel = 1200
        const seconds = Math.max(0.28, Math.min(1.15, Math.abs(velocity) / decel))
        const desired = velocity * seconds / 3
        const current = horizontal ? flick.contentX : flick.contentY
        const target = clamp(current + desired)
        const actual = target - current
        if (Math.abs(actual) < 1)
            return
        const ratio = Math.abs(desired) > 0 ? Math.min(1, Math.abs(actual / desired)) : 1
        glide.stop()
        coasting = true
        glide.duration = Math.max(80, Math.round(seconds * 1000 * ratio))
        glide.to = target
        glide.start()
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
        const now = Date.now()
        if (event.phase === Qt.ScrollBegin) {
            owner.sawMomentum = false
            owner.samples = []
            owner.stopGlide()
            if (horizontal) {
                samples = []
                stopGlide()
            }
        } else if (event.phase === Qt.ScrollMomentum) {
            owner.sawMomentum = true
            owner.samples = []
            if (horizontal)
                samples = []
        }
        // Wayland shares one seat pointing device across mouse and touchpad (often typed TouchPad on laptops),
        // so unphased events carrying angleDelta must stay on the discrete wheel path there.
        const onWayland = wheel.wayland || owner.wayland
        const pixels = (event.pixelDelta.x || event.pixelDelta.y)
            && (phased || !event.angleDelta.x && !event.angleDelta.y
                || (!onWayland && event.device?.type === PointerDevice.TouchPad))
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
        if (target && target.horizontal === lateral && distance) {
            if (pixels) {
                const travel = -distance
                target.move(travel, false)
                if (phased && event.phase !== Qt.ScrollMomentum)
                    target.recordSample(travel, now)
            } else {
                const dir = distance > 0 ? -1 : 1
                let boost = 1
                let dur = target.wheelDuration
                if (!phased && Theme.spatial) {
                    if (now - target.lastWheelAt <= 160 && target.wheelDir === dir)
                        target.wheelBurst = Math.min(4, target.wheelBurst + 1)
                    else
                        target.wheelBurst = 0
                    target.lastWheelAt = now
                    target.wheelDir = dir
                    boost = 1 + target.wheelBurst * 0.25
                    dur = Math.min(Theme.anim.normal, target.wheelDuration + target.wheelBurst * 30)
                } else {
                    target.wheelBurst = 0
                }
                target.move(-distance * target.step * boost / 120, !phased, dur)
            }
        }
        if (event.phase === Qt.ScrollEnd && !owner.sawMomentum && target && target.horizontal === lateral)
            target.coast(now)
        if (gesture && event.phase !== Qt.ScrollEnd)
            owner.release.restart()
        else
            owner.axis = 0
        event.accepted = !!target && target.horizontal === lateral
    }
}
