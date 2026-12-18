pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic as Controls

Item {
    id: view
    property real fontSize: Theme.font.headline
    readonly property real scaledSize: fontSize * UiPrefs.values.lyricsSize / 100
    property bool trackingOnly: false
    readonly property bool observing: trackingOnly || visible
    readonly property var lines: LyricTimeline.lines
    readonly property bool synced: lines.length > 0
    readonly property real delay: Store.config.lyricsOffsetAuto ? Store.latencyMs : Store.config.lyricsOffsetMs || 0
    readonly property color accent: Theme.readable(Theme.followsCover && Theme.artworkAccent.a
        ? Theme.artworkAccent : Theme.primary, Theme.surface)
    property bool following: true
    property real position: 0
    property int active: -1
    property bool registered: false
    function observe(wanted) {
        if (wanted === registered) return
        registered = wanted
        LyricTimeline.viewers += wanted ? 1 : -1
    }
    onObservingChanged: observe(observing)
    Component.onCompleted: observe(observing)
    Component.onDestruction: observe(false)
    onLinesChanged: {
        following = true
        active = -1
        Qt.callLater(updatePosition)
    }
    function updatePosition() {
        position = Store.positionMs() - delay
        const current = LyricTimeline.current(lines, position)
        if (current === active) return
        active = current
        Qt.callLater(follow)
    }
    function browse() {
        glide.stop()
        following = false
    }
    function rearm() {
        wheel.move(0, false)
        following = true
        updatePosition()
        follow()
    }
    function follow() {
        if (!following || trackingOnly || active < 0 || !visible || list.height <= 0 || !list.count) return
        const from = list.contentY
        if (!list.itemAtIndex(active)) list.positionViewAtIndex(active, ListView.Center)
        const line = list.itemAtIndex(active)
        if (!line) return
        const to = wheel.clamp(line.y - list.height * 0.42)
        glide.stop()
        if (!Theme.spatial || Math.abs(from - to) > list.height * 2) {
            list.contentY = to
            return
        }
        list.contentY = from
        glide.to = to
        glide.start()
    }
    NumberAnimation {
        id: glide
        target: list
        property: "contentY"
        duration: Theme.anim.large
        easing.type: Easing.OutCubic
    }
    Timer {
        interval: view.trackingOnly ? 120 : 33
        repeat: true
        running: view.synced && view.observing && Store.playing
        triggeredOnStart: true
        onTriggered: view.updatePosition()
    }
    onDelayChanged: Qt.callLater(updatePosition)
    Connections {
        target: Store
        function onAnchorMsChanged() { if (view.synced) view.updatePosition() }
        function onPlayingChanged() { if (view.synced) view.updatePosition() }
    }

    readonly property ScrollEdges scrollEdges: timedBar.edges
    ListView {
        id: list
        objectName: "lyricList"
        function lineOpacity(top, extent) {
            if (extent <= 0 || extent > height / 2) return 1
            const inset = Math.min(top - contentY, contentY + height - top - extent)
            return Math.max(0, Math.min(1, 1 + 2 * inset / extent))
        }
        Controls.ScrollBar.vertical: ThemedScrollBar {
            id: timedBar
            onPressedChanged: if (pressed) view.browse()
            controlInset: sync.visible ? sync.height + Theme.spacing.large : 0
        }
        property Wheel input: Wheel {
            id: wheel
            flick: list
            onWheel: if (view.synced && timedBar.overflow) view.browse()
        }
        anchors.fill: parent
        visible: !view.trackingOnly && count > 0
        model: view.trackingOnly ? [] : view.synced ? view.lines : LyricTimeline.plain
        clip: true
        spacing: view.synced ? Theme.unit : Theme.spacing.normal
        topMargin: view.synced && contentHeight > height ? height * 0.42 : Theme.spacing.large
        bottomMargin: view.synced && contentHeight > height ? Math.max(height * 0.58, sync.height + Theme.spacing.large * 2) : Theme.spacing.large
        onHeightChanged: Qt.callLater(view.follow)
        onWidthChanged: Qt.callLater(view.follow)
        onVisibleChanged: if (visible) Qt.callLater(view.rearm)
        onCountChanged: if (!view.synced && count) positionViewAtBeginning()
        boundsBehavior: Flickable.StopAtBounds
        delegate: view.synced ? timed : plain
    }

    Component {
        id: timed
        LyricLine {
            required property var modelData
            required property int index
            width: list.width
            opacity: list.lineOpacity(y, height)
            enabled: opacity > 0
            line: modelData
            size: view.scaledSize
            now: view.position
            distance: view.active >= 0 ? Math.abs(index - view.active) : 0
            accent: view.accent
            paired: LyricTimeline.paired
            onSelected: {
                Store.seek(line.startMs)
                view.rearm()
            }
        }
    }
    Component {
        id: plain
        Column {
            id: stanza
            required property var modelData
            width: list.width
            opacity: list.lineOpacity(y, height)
            spacing: Theme.unit
            AppText {
                width: parent.width
                leftPadding: Theme.spacing.large
                rightPadding: Theme.spacing.large
                text: stanza.modelData.text || "\u00a0"
                wrapMode: Text.Wrap
                horizontalAlignment: Text.AlignHCenter
                color: Theme.m3onSurface
                font.pixelSize: view.scaledSize * 0.7
            }
            AppText {
                visible: !!text
                width: parent.width
                leftPadding: Theme.spacing.large
                rightPadding: Theme.spacing.large
                text: stanza.modelData.romanized || ""
                wrapMode: Text.Wrap
                horizontalAlignment: Text.AlignHCenter
                color: Theme.m3onSurfaceVariant
                font.pixelSize: view.scaledSize * 0.56
            }
        }
    }
    IconButton {
        id: sync
        objectName: "syncLyrics"
        anchors.bottom: parent.bottom
        anchors.right: parent.right
        anchors.margins: Theme.spacing.large
        visible: view.synced && !view.following
        icon: "graphic_eq"
        kind: "filled"
        tip: Api.t("jump_to_current_song")
        onClicked: view.rearm()
    }
    EmptyState {
        anchors.centerIn: parent
        visible: !view.trackingOnly && !list.visible
        error: !!LyricTimeline.failure
        icon: "lyrics"
        title: Api.t(!LyricTimeline.key ? "lyrics_idle" : error ? "lyrics_load_failed"
            : LyricTimeline.loading || LyricTimeline.stranded ? "loading_lyrics" : "lyrics_not_found")
        detail: LyricTimeline.failure
        actionLabel: error ? Api.t("retry") : ""
        onAction: LyricTimeline.load(true)
    }
}
