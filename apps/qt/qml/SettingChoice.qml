import QtQuick

SettingRow {
    id: row
    property var encode: value => value
    property var options: []
    property var value: preference ? UiPrefs.values[preference] : Store.config[setting]
    signal chosen(var value)

    readonly property var current: options.find(option => option.value === row.value) || null

    Dropdown {
        id: button
        text: row.current ? row.current.label : (row.options.length > 0 ? row.options[0].label : "")
        onClicked: Nav.menu(row.options.map(option => ({
            label: option.label,
            checked: option.value === row.value,
            disabled: !!option.disabled,
            action: () => {
                if (row.preference)
                    UiPrefs.set(row.preference, option.value)
                else if (row.setting)
                    Store.setConfig(row.setting, row.encode(option.value))
                row.chosen(option.value)
            }
        })), button, 0, button.height + 4)
    }
}
