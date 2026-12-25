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
        return Math.max(from, Math.min(to, Number((from + Math.round((raw - from) / step) * step).toFixed(6))))
    }

    function commit(value) {
        held = NaN
        if (preference) UiPrefs.set(preference, value)
        else if (setting) Store.queueSetting(setting, value)
        committed(value)
    }

    function nudge(direction) {
        commit(snap((shown + step * direction - from) / (to - from)))
    }

    IconButton {
        objectName: "decrease"
        size: Theme.toolbarButton
        icon: "remove"
        tip: row.title + " −"
        disabled: row.shown <= row.from
        onClicked: row.nudge(-1)
    }

    WavySlider {
        Layout.fillWidth: true
        Layout.preferredWidth: Theme.font.normal * 12
        Layout.minimumWidth: Theme.spacing.large * 2
        label: row.title
        keyStep: row.to > row.from ? Math.max(row.step / (row.to - row.from), 0.01) : 0.05
        value: (row.shown - row.from) / (row.to - row.from)
        onMoved: fraction => {
            const next = row.snap(fraction)
            if (next !== row.held)
                row.held_(next)
            row.held = next
        }
        onCommitted: fraction => row.commit(row.snap(fraction))
    }
    IconButton {
        objectName: "increase"
        size: Theme.toolbarButton
        icon: "add"
        tip: row.title + " +"
        disabled: row.shown >= row.to
        onClicked: row.nudge(1)
    }
    AppText {
        Layout.minimumWidth: Math.max(implicitWidth, Theme.font.normal * 5)
        horizontalAlignment: Text.AlignRight
        text: row.format(row.shown)
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.normal
        font.features: { "tnum": 1 }
    }
}
