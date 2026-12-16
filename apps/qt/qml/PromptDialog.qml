import QtQuick
import QtQuick.Layouts

Dialog {
    id: prompt
    objectName: "namePrompt"
    property bool invalid: false
    required property var spec
    function show() {
        promptField.text = spec.value || ""
        open()
        if (spec.input) promptField.focusInput()
    }
    icon: spec.icon || ""
    title: spec.title || ""
    function accept() {
        if (spec.input && promptField.text.trim().length === 0) {
            invalid = true
            promptField.focusInput()
            return
        }
        const done = spec.done
        const answer = promptField.text.trim()
        prompt.close()
        if (done)
            done(answer)
    }
    AppText {
        Layout.fillWidth: true
        visible: !!prompt.spec.text
        text: prompt.spec.text || ""
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.larger
        wrapMode: Text.Wrap
    }
    TextInputField {
        id: promptField
        objectName: "promptField"
        onTextChanged: prompt.invalid = false
        Layout.fillWidth: true
        visible: !!prompt.spec.input
        placeholder: prompt.spec.placeholder || ""
        onAccepted: prompt.accept()
    }
    AppText {
        objectName: "nameRequired"
        Layout.fillWidth: true
        visible: prompt.invalid && !!text
        text: prompt.spec.requiredMessage || ""
        color: Theme.error
        wrapMode: Text.Wrap
    }
    actions: [
        TextButton {
            visible: !!prompt.spec.folder
            icon: "folder"
            kind: "text"
            text: Api.t("add_folder")
            onClicked: Nav.folderRequested(path => {
                const load = prompt.spec.folder
                prompt.close()
                load(path)
            })
        },
        TextButton { kind: "text"; text: Api.t("cancel"); onClicked: prompt.close() },
        TextButton {
            text: prompt.spec.confirm || Api.t("qt_ok")
            disabled: !!prompt.spec.input && !prompt.spec.requiredMessage && promptField.text.trim().length === 0
            onClicked: prompt.accept()
        }
    ]
}
