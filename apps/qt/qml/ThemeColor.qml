pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: field
    required property ThemeDraft draft
    required property string token
    readonly property string value: token === "seed" ? draft.seed : draft.vars[token]
    readonly property string label: Api.t(token === "seed" ? "theme_seed_color" : token)
    signal pick()
    Layout.fillWidth: true
    Layout.minimumWidth: 0
    spacing: Theme.unit

    AppText {
        Layout.fillWidth: true
        text: field.label
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.smaller
        elide: Text.ElideRight
    }
    RowLayout {
        Layout.fillWidth: true
        spacing: Theme.spacing.small
        Rectangle {
            implicitWidth: input.implicitHeight
            implicitHeight: implicitWidth
            radius: Theme.rounding.small
            color: field.value
            border.width: 1
            border.color: Theme.outline
            StateLayer {
                label: field.label
                radius: parent.radius
                onActivated: field.pick()
            }
        }
        TextInputField {
            id: input
            objectName: "hex." + field.token
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            text: field.value
            placeholder: field.label
            border.width: field.draft.hex(text) ? 0 : 1
            border.color: Theme.error
            onEdited: value => {
                if (field.draft.hex(value) && value.replace("#","").length === 6)
                    field.draft.change(field.token,value)
            }
            onCommitted: value => {
                field.draft.change(field.token,value)
                text = Qt.binding(() => field.value)
            }
        }
    }
}
