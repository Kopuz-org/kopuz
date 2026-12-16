pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: form
    property string title: ""
    property var fields: []
    property var answers: ({})
    property var problems: ({})
    signal answer(string key, string value)
    // Only explicit Save forms stage text before focus leaves the editor.
    property bool stageText: false

    Layout.fillWidth: true
    spacing: 20

    // Keep editors and their focus alive while a value changes.
    readonly property string layoutKey: JSON.stringify(fields.filter(field => Api.formVisible(field, answers))
        .map(field => ({key:field.key, section:field.section ? Api.text(field.section) : ""})))
    readonly property var sections: {
        const grouped = new Map()
        for (const field of JSON.parse(layoutKey)) {
            if (!grouped.has(field.section)) grouped.set(field.section, [])
            grouped.get(field.section).push(field.key)
        }
        return Array.from(grouped, ([title, keys]) => ({ title, keys }))
    }

    Repeater {
        model: form.sections
        delegate: SettingsCard {
            id: card
            required property var modelData
            title: modelData.title || form.title
            Repeater {
                model: card.modelData.keys
                delegate: SchemaField {
                    required property var modelData
                    field: form.fields.find(item => item.key === modelData) || ({})
                    value: form.answers[modelData] || ""
                    problem: form.problems[modelData] || ""
                    onDrafted: value => { if (form.stageText) form.answer(modelData, value) }
                    onChanged: value => form.answer(modelData, value)
                }
            }
        }
    }
}
