import QtQuick
import QtQuick.Layouts

/// The rows of a form the daemon describes, grouped into cards by the sections its fields name.
/// The answers live with the caller; every change comes back through `answer`.
ColumnLayout {
    id: form
    property var fields: []
    property var answers: ({})
    property var problems: ({})
    signal answer(string key, string value)

    Layout.fillWidth: true
    spacing: 20

    readonly property var sections: {
        const order = []
        const grouped = {}
        for (const field of form.fields) {
            if (!Api.formVisible(field, form.answers))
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
            title: modelData.title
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
