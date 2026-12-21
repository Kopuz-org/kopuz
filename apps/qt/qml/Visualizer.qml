pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: viz
    property string mode: UiPrefs.values.visualizer
    property real intensity: Math.max(0.2, Math.min(1.0, UiPrefs.values.visualizerIntensity / 100))
    property color accent: Theme.primary
    property color secondary: Theme.tertiary
    property real innerRadius: 0
    property bool compact: false
    property bool live: true

    readonly property bool watching: live && visible && mode !== "off" && UiPrefs.values.motion !== "off"
        && (!Window.window || Window.window.visible)
    property bool held: false
    onWatchingChanged: {
        if (watching && !held) {
            held = true
            Spectrum.acquire()
        } else if (!watching && held) {
            held = false
            Spectrum.release()
        }
    }
    Component.onCompleted: {
        if (watching && !held) {
            held = true
            Spectrum.acquire()
        }
    }
    Component.onDestruction: {
        if (held) {
            held = false
            Spectrum.release()
        }
    }

    readonly property string effectiveMode: compact && mode === "radial" ? "mirror" : mode
    readonly property int bandCount: 32
    readonly property real strength: intensity * (compact ? 0.42 : 0.72)

    function bandValue(idx) {
        const list = Spectrum.bands
        if (!list || list.length === 0)
            return 0
        const clamped = Math.max(0, Math.min(list.length - 1, idx))
        return Math.max(0, Math.min(1, Number(list[clamped]) || 0))
    }

    function bandColor(fraction, energy) {
        const t = Math.max(0, Math.min(1, fraction))
        const r = accent.r + (secondary.r - accent.r) * t
        const g = accent.g + (secondary.g - accent.g) * t
        const b = accent.b + (secondary.b - accent.b) * t
        const alpha = Math.min(0.95, (0.28 + 0.72 * energy) * viz.strength)
        return Qt.rgba(r, g, b, alpha)
    }

    opacity: Spectrum.active ? 1 : 0
    Behavior on opacity {
        NumberAnimation {
            duration: Theme.anim.normal
            easing.type: Easing.OutCubic
        }
    }

    // Mode 1: Crisp rounded vertical spectrum bars.
    Loader {
        anchors.fill: parent
        active: viz.effectiveMode === "bars"
        sourceComponent: Item {
            id: barsRoot
            readonly property real gap: Math.max(2, Math.min(6, width / (viz.bandCount * 4.5)))
            readonly property real barWidth: Math.max(2, (width - gap * (viz.bandCount - 1)) / viz.bandCount)
            Repeater {
                model: viz.bandCount
                delegate: Rectangle {
                    required property int index
                    readonly property real value: viz.bandValue(index)
                    readonly property real targetHeight: Math.max(2, value * barsRoot.height * (0.35 + 0.65 * viz.intensity))
                    x: index * (barsRoot.barWidth + barsRoot.gap)
                    y: barsRoot.height - height
                    width: barsRoot.barWidth
                    height: targetHeight
                    radius: Math.min(width / 2, Theme.rounding.small)
                    color: viz.bandColor(index / Math.max(1, viz.bandCount - 1), value)
                }
            }
        }
    }

    // Mode 2: Center-out symmetrical capsule mirror equalizer.
    Loader {
        anchors.fill: parent
        active: viz.effectiveMode === "mirror"
        sourceComponent: Item {
            id: mirrorRoot
            readonly property int count: viz.bandCount
            readonly property real gap: Math.max(2, Math.min(6, width / (count * 4.5)))
            readonly property real barWidth: Math.max(2, (width - gap * (count - 1)) / count)
            Repeater {
                model: mirrorRoot.count
                delegate: Rectangle {
                    required property int index
                    // Bass pulses from the center outward, highs fan cleanly to the edges.
                    readonly property real distFromCenter: Math.abs(index - (mirrorRoot.count - 1) / 2) / ((mirrorRoot.count - 1) / 2)
                    readonly property int srcBand: Math.round(distFromCenter * (viz.bandCount - 1))
                    readonly property real value: viz.bandValue(srcBand)
                    readonly property real targetHeight: Math.max(3, value * mirrorRoot.height * (0.32 + 0.68 * viz.intensity))
                    x: index * (mirrorRoot.barWidth + mirrorRoot.gap)
                    y: (mirrorRoot.height - height) / 2
                    width: mirrorRoot.barWidth
                    height: targetHeight
                    radius: width / 2
                    color: viz.bandColor(distFromCenter, value)
                }
            }
        }
    }

    // Mode 3: Circular radial halo radiating around artwork in Now Playing.
    Loader {
        anchors.fill: parent
        active: viz.effectiveMode === "radial"
        sourceComponent: Item {
            id: radialRoot
            readonly property int rays: 48
            readonly property real baseRadius: viz.innerRadius > 0
                ? viz.innerRadius : Math.min(width, height) * 0.28
            readonly property real maxReach: Math.max(16, Math.min(width, height) * 0.48 - baseRadius)
            readonly property real rayWidth: Math.max(2.5, Math.min(6, (2 * Math.PI * baseRadius) / (rays * 2.1)))
            readonly property real cx: width / 2
            readonly property real cy: height / 2

            Repeater {
                model: radialRoot.rays
                delegate: Item {
                    required property int index
                    // Mirror spectrum around left & right halves of the circle.
                    readonly property real halfFrac: {
                        const half = radialRoot.rays / 2
                        const pos = index < half ? index : (radialRoot.rays - 1 - index)
                        return pos / Math.max(1, half - 1)
                    }
                    readonly property int srcBand: Math.round(halfFrac * (viz.bandCount - 1))
                    readonly property real value: viz.bandValue(srcBand)
                    readonly property real rayLen: Math.max(4, value * radialRoot.maxReach * (0.4 + 0.6 * viz.intensity))
                    x: radialRoot.cx
                    y: radialRoot.cy
                    rotation: (index / radialRoot.rays) * 360
                    Rectangle {
                        x: -radialRoot.rayWidth / 2
                        y: -(radialRoot.baseRadius + parent.rayLen)
                        width: radialRoot.rayWidth
                        height: parent.rayLen
                        radius: radialRoot.rayWidth / 2
                        color: viz.bandColor(parent.halfFrac, parent.value)
                    }
                }
            }
        }
    }

    // Mode 4: Smooth oscilloscope waveform curve (repaints strictly on fresh frames).
    Loader {
        anchors.fill: parent
        active: viz.effectiveMode === "wave"
        sourceComponent: Canvas {
            id: waveCanvas
            renderStrategy: Canvas.Cooperative
            Connections {
                target: Spectrum
                function onFrameChanged() {
                    if (waveCanvas.visible && waveCanvas.width > 0 && waveCanvas.height > 0)
                        waveCanvas.requestPaint()
                }
            }
            onWidthChanged: if (visible) requestPaint()
            onHeightChanged: if (visible) requestPaint()
            onPaint: {
                const ctx = getContext("2d")
                ctx.clearRect(0, 0, width, height)
                const pts = Spectrum.waveform
                if (!pts || pts.length < 2)
                    return

                const midY = height / 2
                const amp = height * 0.44 * (0.4 + 0.6 * viz.intensity)
                const step = width / (pts.length - 1)

                const grad = ctx.createLinearGradient(0, 0, width, 0)
                grad.addColorStop(0, Qt.rgba(viz.accent.r, viz.accent.g, viz.accent.b, viz.strength))
                grad.addColorStop(0.5, Qt.rgba(
                    (viz.accent.r + viz.secondary.r) * 0.5,
                    (viz.accent.g + viz.secondary.g) * 0.5,
                    (viz.accent.b + viz.secondary.b) * 0.5,
                    Math.min(0.95, viz.strength * 1.15)
                ))
                grad.addColorStop(1, Qt.rgba(viz.secondary.r, viz.secondary.g, viz.secondary.b, viz.strength))

                const fillGrad = ctx.createLinearGradient(0, 0, 0, height)
                fillGrad.addColorStop(0, Qt.rgba(viz.accent.r, viz.accent.g, viz.accent.b, viz.strength * 0.24))
                fillGrad.addColorStop(0.5, Qt.rgba(viz.secondary.r, viz.secondary.g, viz.secondary.b, viz.strength * 0.08))
                fillGrad.addColorStop(1, Qt.rgba(viz.accent.r, viz.accent.g, viz.accent.b, viz.strength * 0.24))

                ctx.beginPath()
                ctx.moveTo(0, midY - (Number(pts[0]) || 0) * amp)
                for (let i = 1; i < pts.length; i++) {
                    const prevX = (i - 1) * step
                    const prevY = midY - (Number(pts[i - 1]) || 0) * amp
                    const currX = i * step
                    const currY = midY - (Number(pts[i]) || 0) * amp
                    const cx = (prevX + currX) * 0.5
                    const cy = (prevY + currY) * 0.5
                    ctx.quadraticCurveTo(prevX, prevY, cx, cy)
                }
                const lastY = midY - (Number(pts[pts.length - 1]) || 0) * amp
                ctx.lineTo(width, lastY)

                ctx.lineWidth = viz.compact ? 2.2 : 3.0
                ctx.lineCap = "round"
                ctx.lineJoin = "round"
                ctx.strokeStyle = grad
                ctx.stroke()

                // Soft translucent ribbon back to centerline.
                ctx.lineTo(width, midY)
                ctx.lineTo(0, midY)
                ctx.closePath()
                ctx.fillStyle = fillGrad
                ctx.fill()
            }
        }
    }
}
