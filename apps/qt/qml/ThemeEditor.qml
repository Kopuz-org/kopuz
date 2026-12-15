import QtQuick
import QtQuick.Layouts

Dialog {
    id: editor
    icon: "edit"
    title: qsTr("Theme editor")
    width: Math.min(720, (parent ? parent.width : 760) - 48)

    property var vars: ({})
    property string base: "default"
    readonly property var keys: Object.keys(Palettes.named["default"])
    readonly property bool valid: name.text.trim().length > 0 && keys.every(key => /^#[0-9a-fA-F]{6}$/.test(vars[key] || ""))

    property string editingId: ""

    function start(from) {
        base = from || Store.config.theme || "default"
        const custom = (Store.config.customThemes || {})[base]
        editingId = custom ? base : ""
        vars = Object.assign({}, Palettes.named["default"], Palettes.named[base] || {}, custom ? custom.vars : {})
        name.text = custom ? custom.name || base : ""
        author.text = ""
        about.text = ""
        open()
    }

    function set(key, value) {
        const next = Object.assign({}, vars)
        next[key] = value
        vars = next
    }

    function slug() {
        const clean = name.text.trim().toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "")
        if (clean)
            return "custom-" + clean
        let hash = 0
        const raw = name.text.trim()
        for (let i = 0; i < raw.length; i++)
            hash = ((hash << 5) - hash + raw.charCodeAt(i)) | 0
        return "custom-" + (hash >>> 0).toString(36)
    }

    function save(share) {
        const id = slug()
        const edits = [{ customThemes: { put: { name: id, theme: { name: name.text.trim(), vars: vars } } } }, { theme: id }]
        if (editingId && editingId !== id)
            edits.unshift({ customThemes: { remove: editingId } })
        Api.call("EditConfig", { edits: edits }, report => {
            if (report.view)
                Store.configView = report.view
            Store.raise(qsTr("Saved %1").arg(name.text.trim()))
        })
        if (share)
            Api.call("SubmitCommunityTheme", { name: name.text.trim(), author: author.text.trim(), description: about.text.trim(), vars: vars }, () => Store.raise(qsTr("Shared with the community")))
        close()
    }

    Rectangle {
        Layout.fillWidth: true
        Layout.preferredHeight: 92
        radius: Theme.rounding.normal
        color: editor.vars.bg || "#000000"
        border.width: 1
        border.color: editor.vars.surface || "#444444"
        RowLayout {
            anchors.fill: parent
            anchors.margins: 14
            spacing: 14
            Rectangle {
                Layout.preferredWidth: 64
                Layout.preferredHeight: 64
                radius: 8
                color: editor.vars.raised || "#111111"
                Rectangle { anchors.centerIn: parent; width: 28; height: 28; radius: 14; color: editor.vars.accent || "#ffffff" }
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 4
                AppText { text: name.text || qsTr("Your theme"); color: editor.vars.text || "#ffffff"; font.pixelSize: Theme.font.large; font.weight: Font.Bold }
                AppText { text: qsTr("Muted text and a progress bar"); color: editor.vars["text-muted"] || "#999999"; font.pixelSize: Theme.font.normal }
                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 4
                    radius: 2
                    color: editor.vars.surface || "#444444"
                    Rectangle { width: parent.width * 0.4; height: parent.height; radius: 2; color: editor.vars.progress || editor.vars.accent || "#ffffff" }
                }
            }
            Rectangle {
                implicitWidth: 72
                implicitHeight: 32
                radius: 16
                color: editor.vars.highlight || "#888888"
                AppText { anchors.centerIn: parent; text: Api.t("play"); color: editor.vars.bg || "#000000"; font.weight: Font.DemiBold }
            }
        }
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: 12
        TextInputField { id: name; Layout.fillWidth: true; placeholder: Api.t("source_name") }
        Dropdown {
            id: from
            text: qsTr("Start from: %1").arg(editor.base)
            onClicked: Nav.menu(Palettes.order.map(theme => ({ label: theme, checked: theme === editor.base, action: () => {
                editor.base = theme
                editor.vars = Object.assign({}, Palettes.named["default"], Palettes.named[theme])
            } })), from, 0, from.height + 4)
        }
    }

    GridLayout {
        Layout.fillWidth: true
        columns: editor.width > 600 ? 2 : 1
        columnSpacing: 16
        rowSpacing: 6
        Repeater {
            model: editor.keys
            delegate: RowLayout {
                required property string modelData
                Layout.fillWidth: true
                spacing: 10
                Rectangle {
                    Layout.preferredWidth: 28
                    Layout.preferredHeight: 28
                    radius: 6
                    color: /^#[0-9a-fA-F]{6}$/.test(editor.vars[modelData] || "") ? editor.vars[modelData] : "transparent"
                    border.width: 1
                    border.color: Theme.outlineVariant
                }
                AppText {
                    Layout.preferredWidth: 110
                    text: modelData
                    color: Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.small
                }
                TextInputField {
                    Layout.fillWidth: true
                    implicitHeight: 34
                    text: editor.vars[modelData] || ""
                    onEdited: value => editor.set(modelData, value.trim())
                }
            }
        }
    }

    AppText {
        Layout.topMargin: 8
        text: qsTr("To share it")
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.smaller
        font.weight: Font.DemiBold
    }
    RowLayout {
        Layout.fillWidth: true
        spacing: 12
        TextInputField { id: author; Layout.fillWidth: true; Layout.preferredWidth: 1; placeholder: qsTr("Your name") }
        TextInputField { id: about; Layout.fillWidth: true; Layout.preferredWidth: 2; placeholder: qsTr("A line about it") }
    }

    actions: [
        TextButton { kind: "text"; text: Api.t("cancel"); onClicked: editor.close() },
        TextButton { kind: "outlined"; text: qsTr("Save and Share"); disabled: !editor.valid || !author.text.trim(); onClicked: editor.save(true) },
        TextButton { text: Api.t("save"); disabled: !editor.valid; onClicked: editor.save(false) }
    ]
}
