import QtQuick
import QtQuick.Layouts

/// A stored setting with a few named values, chosen from a menu that opens under its button.
/// `options` is `[{ value, label }]`.
SettingRow {
    id: row
    property var options: []
    property var value: Store.config[setting]
    signal chosen(var value)

    readonly property var current: options.find(option => option.value === row.value) || null

    Dropdown {
        id: button
        text: row.current ? row.current.label : (row.options.length > 0 ? row.options[0].label : "")
        onClicked: Nav.menu(row.options.map(option => ({
            label: option.label,
            checked: option.value === row.value,
            action: () => {
                if (row.setting)
                    Store.setConfig(row.setting, option.value)
                row.chosen(option.value)
            }
        })), button, 0, button.height + 4)
    }
}
