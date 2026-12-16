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

    Layout.fillWidth: true
    spacing: 20

    // Keep editors and their focus alive while a value changes.
    readonly property string visibleKeys: JSON.stringify(fields.filter(field => Api.formVisible(field, answers)).map(field => field.key))
    readonly property var sections: {
        const visible = new Set(JSON.parse(visibleKeys))
        const order = []
        const grouped = {}
        for (const field of form.fields) {
            if (!visible.has(field.key))
                continue
            const title = field.section ? Api.text(field.section) : ""
            if (!grouped[title]) {
                grouped[title] = []
                order.push(title)
            }
            grouped[title].push(field)
        }
        return order.map(title => ({ title: title, fields: grouped[title] }))
    }

    Repeater {
        model: form.sections
        delegate: SettingsCard {
            id: card
            required property var modelData
            title: modelData.title || form.title
            Repeater {
                model: card.modelData.fields
                delegate: SchemaField {
                    required property var modelData
                    field: modelData
                    value: form.answers[modelData.key] || ""
                    problem: form.problems[modelData.key] || ""
                    onChanged: value => form.answer(modelData.key, value)
                }
            }
        }
    }
}
