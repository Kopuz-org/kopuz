import QtQuick
import QtQuick.Layouts

SettingRow {
    id: row
    property real from: 0
    property real to: 1
    property real step: 1
    property real value: preference ? UiPrefs.values[preference] : setting ? Store.config[setting] || 0 : 0
    property var format: value => String(value)
    property real held: NaN
    signal committed(real value)
    signal held_(real value)

    readonly property real shown: isNaN(held) ? value : held

    function snap(fraction) {
        const raw = from + fraction * (to - from)
        return Math.round(raw / step) * step
    }

    WavySlider {
        Layout.preferredWidth: Math.max(60, Math.min(200, row.width * 0.32))
        label: row.title
        keyStep: row.to > row.from ? Math.max(row.step / (row.to - row.from), 0.01) : 0.05
        value: (row.shown - row.from) / (row.to - row.from)
        onMoved: fraction => {
            const next = row.snap(fraction)
            if (next !== row.held)
                row.held_(next)
            row.held = next
        }
        onCommitted: fraction => {
            const snappedValue = row.snap(fraction)
            row.held = NaN
            if (row.preference)
                UiPrefs.set(row.preference, snappedValue)
            row.committed(snappedValue)
        }
    }
    AppText {
        Layout.preferredWidth: 64
        horizontalAlignment: Text.AlignRight
        text: row.format(row.shown)
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.normal
        font.features: { "tnum": 1 }
    }
}
