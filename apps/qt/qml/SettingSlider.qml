import QtQuick
import QtQuick.Layouts

/// A number set by dragging, saved when the drag ends rather than at every step. `format` turns
/// the value into its label; the slider snaps to `step`.
SettingRow {
    id: row
    property real from: 0
    property real to: 1
    property real step: 1
    property real value: 0
    property var format: value => String(value)
    property real held: NaN
    signal committed(real value)

    readonly property real shown: isNaN(held) ? value : held

    function snap(fraction) {
        const raw = from + fraction * (to - from)
        return Math.round(raw / step) * step
    }

    WavySlider {
        Layout.preferredWidth: 200
        value: (row.shown - row.from) / (row.to - row.from)
        onMoved: fraction => row.held = row.snap(fraction)
        onCommitted: fraction => {
            const final = row.snap(fraction)
            row.held = NaN
            row.committed(final)
        }
    }
    Text {
        Layout.preferredWidth: 64
        horizontalAlignment: Text.AlignRight
        text: row.format(row.shown)
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.normal
        font.features: { "tnum": 1 }
    }
}
