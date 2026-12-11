import QtQuick

/// A stored on or off setting. `fallback` is what an unset optional setting means.
SettingRow {
    id: row
    property bool fallback: false
    property var value: Store.config[setting]
    readonly property bool on: value === undefined || value === null ? fallback : !!value
    signal toggled(bool value)

    Switch {
        checked: row.on
        onToggled: value => {
            if (row.setting)
                Store.setConfig(row.setting, value)
            row.toggled(value)
        }
    }
}
