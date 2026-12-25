pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

RowLayout {
    id: row
    LayoutMirroring.enabled: false
    LayoutMirroring.childrenInherit: true
    property bool clocks: true
    property color ink: Theme.m3onSurfaceVariant
    property bool remaining: false
    property real factor: 1
    property real hit: Theme.spacing.large * factor
    readonly property real reading: playhead.shown
    readonly property int readingSec: Math.floor(reading / 1000)
    readonly property string trailing: remaining && Store.durationMs > 0
        ? "-" + Api.clock(Math.max(0, Store.durationMs - readingSec * 1000)) : Api.clock(Store.durationMs)
    Layout.fillWidth: true
    spacing: Theme.spacing.small * factor
    Playhead { id: playhead; active: row.visible && Desktop.showing(row.Window.window) }
    TextMetrics {
        id: metrics
        font: elapsed.font
        text: Store.durationMs >= 3600000 ? "-88:88:88" : "-88:88"
    }
    function visualRanges(ranges, played) {
        const merged = []
        for (const range of ranges) {
            if (!(range.total > 0)) continue
            const start = Math.min(1, Math.max(0, (range.start || 0) / range.total))
            const end = Math.min(1, Math.max(start, (range.end || 0) / range.total))
            if (start === end) continue
            const last = merged[merged.length - 1]
            if (last && start - last.end <= 0.0075)
                last.end = Math.max(last.end, end)
            else
                merged.push({ start, end })
        }
        const next = merged.find(range => range.end >= played && range.start <= played + 0.05)
        if (next && next.start > played) next.start = played
        return merged
    }
    property var cachedRanges: []
    readonly property int rangeBucket: Math.floor(seek.shown * 100)
    function updateRanges() {
        const next = visualRanges(Store.buffered, seek.shown)
        if (next.length === cachedRanges.length && next.every((item, index) =>
                Math.abs(item.start - cachedRanges[index].start) < 0.001
                && Math.abs(item.end - cachedRanges[index].end) < 0.001))
            return
        cachedRanges = next
    }
    onRangeBucketChanged: updateRanges()
    Connections {
        target: Store
        function onBufferedChanged() { row.updateRanges() }
    }
    Component.onCompleted: updateRanges()

    AppText {
        id: elapsed
        visible: row.clocks
        Layout.preferredWidth: Math.ceil(metrics.advanceWidth)
        horizontalAlignment: Text.AlignRight
        text: Api.clock(row.readingSec * 1000)
        color: row.ink
        font.pixelSize: Math.round(Theme.font.small * row.factor)
        font.features: { "tnum": 1 }
    }
    WavySlider {
        id: seek
        objectName: "seekSlider"
        Layout.fillWidth: true
        Layout.minimumWidth: Theme.spacing.extraLarge
        label: Api.t("seek_position")
        hit: row.hit
        value: playhead.fraction
        active: Theme.primaryIndicator
        wavy: Store.playing
        disabled: !Store.canSeek
        scanning: Store.opening
        keyStep: Store.durationMs > 0 ? Math.min(1, 5000 / Store.durationMs) : 0
        ranges: row.cachedRanges
        onMoved: value => playhead.scrub = value * Store.durationMs
        onCommitted: value => {
            Store.seek(value * Store.durationMs)
            playhead.release()
        }
        onCanceled: playhead.scrub = -1
        Tooltip {
            delay: 0
            x: Math.round(seek.hoverFraction * seek.width - width / 2)
            shown: seek.hovered && !seek.disabled
            text: Api.clock(seek.hoverFraction * Store.durationMs)
        }
    }
    AppText {
        visible: row.clocks
        Layout.preferredWidth: Math.ceil(metrics.advanceWidth)
        Layout.fillHeight: true
        verticalAlignment: Text.AlignVCenter
        text: row.trailing
        color: row.ink
        font: elapsed.font
        StateLayer {
            objectName: "toggleRemaining"
            disabled: Store.durationMs <= 0
            label: row.trailing
            radius: Theme.rounding.small
            onActivated: row.remaining = !row.remaining
        }
    }
}
