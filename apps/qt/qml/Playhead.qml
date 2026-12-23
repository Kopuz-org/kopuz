import QtQuick

QtObject {
    id: playhead
    property bool active: true
    property real ms: 0
    property real scrub: -1
    readonly property real shown: scrub >= 0 ? scrub : ms
    readonly property real fraction: Store.durationMs > 0 ? shown / Store.durationMs : 0

    Component.onCompleted: snap()
    onActiveChanged: if (active) snap()

    function release() {
        if (scrub >= 0)
            settle.restart()
    }

    function snap() {
        ms = Store.positionMs()
    }

    // The bar moves less than a pixel per tick. Redrawing it every display frame
    // kept the whole window rendering at 120 Hz on ProMotion screens.
    property Timer ticks: Timer {
        interval: 100
        repeat: true
        running: playhead.active && Store.playing && !Store.opening
        onTriggered: {
            const target = Store.positionMs()
            const error = target - playhead.ms
            if (Math.abs(error) > 1500) {
                playhead.ms = target
                return
            }
            const step = interval * (Store.speed > 0 ? Store.speed : 1)
            const next = playhead.ms + step + (error - step) * 0.2
            playhead.ms = Store.durationMs > 0 ? Math.min(next, Store.durationMs) : next
        }
    }

    property Timer settle: Timer {
        interval: 1500
        onTriggered: playhead.scrub = -1
    }

    property Connections follow: Connections {
        target: Store
        function onAnchorMsChanged() {
            if (playhead.settle.running) {
                playhead.settle.stop()
                playhead.scrub = -1
                playhead.snap()
            } else if (!Store.playing || Math.abs(Store.positionMs() - playhead.ms) > 1500) {
                playhead.snap()
            }
        }
        function onTrackChanged() {
            playhead.settle.stop()
            playhead.scrub = -1
            playhead.snap()
        }
        function onPlayingChanged() { playhead.snap() }
    }
}
