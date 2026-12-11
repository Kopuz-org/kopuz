import QtQuick

/// The playhead, ticking while the music plays and still while it doesn't.
QtObject {
    id: playhead
    property real ms: 0
    property real scrub: -1
    readonly property real shown: scrub >= 0 ? scrub : ms
    readonly property real fraction: Store.durationMs > 0 ? shown / Store.durationMs : 0

    property Timer timer: Timer {
        interval: 200
        repeat: true
        running: Store.playing
        triggeredOnStart: true
        onTriggered: playhead.ms = Store.positionMs()
    }

    property Connections follow: Connections {
        target: Store
        function onAnchorMsChanged() { playhead.ms = Store.positionMs() }
        function onTrackChanged() { playhead.ms = Store.positionMs() }
    }
}
