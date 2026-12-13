import QtQuick

SettingRow {
    id: row
    property bool fallback: false
    property var value: preference ? UiPrefs.values[preference] : Store.config[setting]
    readonly property bool on: value === undefined || value === null ? fallback : !!value
    signal toggled(bool value)

    Switch {
        label: row.title
        checked: row.on
        onToggled: value => {
            if (row.preference)
                UiPrefs.set(row.preference, value)
            else if (row.setting)
                Store.setConfig(row.setting, value)
            row.toggled(value)
        }
    }
}
