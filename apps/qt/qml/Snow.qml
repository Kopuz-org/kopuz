import QtQuick

/** Snow for a moment at launch on Christmas Eve and Christmas Day, stirred by the pointer and by moving the window. */
Item {
    id: snow
    property bool started: false
    property bool falling: false
    readonly property bool wanted: UiPrefs.values.snow && Theme.spatial
    readonly property var host: Window.window

    readonly property real snowfall: 16
    readonly property real life: 32
    readonly property real most: 220
    property real age: 0
    property real owed: 0
    property real fade: 1
    property bool leaving: false
    property var flakes: []
    property var pointer: null
    property var carried: null

    clip: true
    visible: falling

    function festive(date) { return date.getMonth() === 11 && (date.getDate() === 24 || date.getDate() === 25) }

    /** Has one chance per launch, once the stored preferences are in. */
    function start(date) {
        if (started)
            return
        started = true
        falling = festive(date) && wanted
    }

    function clamped(x, y, longest) {
        const length = Math.hypot(x, y)
        const by = length > longest ? longest / length : 1
        return { x: x * by, y: y * by }
    }
    function push(flake, x, y) {
        const next = clamped(flake.vx + x, flake.vy + y, 700)
        flake.vx = next.x
        flake.vy = next.y
    }
    function rate() {
        const filled = Math.min(width * height / 8000, most)
        const ends = Math.min(age / 3, (snowfall - age) / 5)
        return filled / (Math.max(1, height) / 100) * Math.max(0, Math.min(1, ends))
    }
    /** The acceleration the pointer gives a flake: aside, along with it, and round behind it. */
    function stir(flake, at) {
        const dx = flake.x - at.x
        const dy = flake.y - at.y
        const distance = Math.hypot(dx, dy)
        if (distance >= 130 || distance <= 0.001)
            return { x: 0, y: 0 }
        const near = (1 - distance / 130) ** 2
        const ax = dx / distance
        const ay = dy / distance
        const speed = Math.hypot(at.vx, at.vy)
        const round = 1.5 * speed * Math.sign(at.vx * ay - at.vy * ax)
        const away = 50 + 1.2 * speed
        return { x: (ax * away + at.vx * 2.5 + ay * round) * near, y: (ay * away + at.vy * 2.5 - ax * round) * near }
    }
    function step(dt, at) {
        age += dt
        leaving = leaving || age >= life || !wanted
        if (leaving)
            fade = Math.max(0, fade - dt / 0.6)
        owed += rate() * dt
        while (owed >= 1) {
            --owed
            const depth = Math.random() ** 2
            const radius = 1.2 + 2.3 * depth
            flakes.push({ x: Math.random() * width, y: -radius, vx: 0, vy: 60 + 80 * depth, depth, radius,
                phase: Math.random() * Math.PI * 2 })
        }
        for (const flake of flakes) {
            const sway = Math.sin(age * (0.6 + 0.5 * flake.depth) + flake.phase) * (12 + 14 * flake.depth)
            const settled = 1 - Math.exp(-dt / (0.35 + 0.25 * flake.depth))
            push(flake, (sway - flake.vx) * settled, (60 + 80 * flake.depth - flake.vy) * settled)
            if (at) {
                const by = stir(flake, at)
                push(flake, by.x * dt, by.y * dt)
            }
            flake.x += flake.vx * dt
            flake.y += flake.vy * dt
            const span = width + 2 * flake.radius
            flake.x = ((flake.x + flake.radius) % span + span) % span - flake.radius
        }
        flakes = flakes.filter(flake => flake.y < height + flake.radius)
        if (fade <= 0 || (age >= snowfall && !flakes.length))
            falling = false
    }
    /** The window changed speed and the air in it did not, yet. */
    function follow(dt) {
        const now = { x: host.x, y: host.y, width: host.width, height: host.height, vx: 0, vy: 0 }
        const last = carried
        carried = now
        if (!last)
            return
        const dx = now.x - last.x
        const dy = now.y - last.y
        const dragged = last.width === now.width && last.height === now.height && Math.hypot(dx, dy) < 400
        const speed = dragged ? clamped(dx / dt, dy / dt, 1500) : { x: 0, y: 0 }
        const eased = 1 - Math.exp(-dt / 0.06)
        const cx = (speed.x - last.vx) * eased
        const cy = (speed.y - last.vy) * eased
        now.vx = last.vx + cx
        now.vy = last.vy + cy
        for (const flake of flakes)
            push(flake, -cx * (0.5 + 0.4 * flake.depth), -cy * (0.5 + 0.4 * flake.depth))
    }

    FrameAnimation {
        id: frames
        running: snow.falling && Desktop.showing(snow.host)
        onTriggered: {
            const dt = Math.min(0.05, Math.max(0, frameTime))
            if (!dt)
                return
            if (snow.host)
                snow.follow(dt)
            const at = hover.hovered ? { x: hover.point.position.x, y: hover.point.position.y, vx: 0, vy: 0 } : null
            if (at && snow.pointer) {
                const moved = snow.clamped((at.x - snow.pointer.x) / dt, (at.y - snow.pointer.y) / dt, 2000)
                at.vx = moved.x
                at.vy = moved.y
            }
            snow.pointer = at
            snow.step(dt, at)
        }
    }
    HoverHandler { id: hover; enabled: snow.falling }

    Repeater {
        model: snow.falling ? Math.ceil(snow.most * 1.5) : 0
        delegate: Rectangle {
            id: disc
            required property int index
            readonly property var flake: snow.flakes[index] || null
            readonly property real across: flake ? flake.radius * 2 : 0
            visible: !!flake
            x: flake ? flake.x - flake.radius : 0
            y: flake ? flake.y - flake.radius : 0
            width: across
            height: across
            radius: across / 2
            color: Theme.dark ? "#ffffff" : "#94a3b8"
            opacity: flake ? (0.35 + 0.5 * flake.depth) * (Theme.dark ? 1 : 0.55) * snow.fade : 0
            Rectangle {
                visible: !!disc.flake && disc.flake.depth > 0.3
                anchors.centerIn: parent
                width: parent.width * 1.8
                height: width
                radius: width / 2
                color: parent.color
                opacity: 0.25
            }
        }
    }
}
