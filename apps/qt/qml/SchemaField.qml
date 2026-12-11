import QtQuick
import QtQuick.Dialogs
import QtQuick.Layouts

/// One field of a daemon-described form, drawn by its kind: text, secret, address, switch,
/// folder, folders, choice or note.
ColumnLayout {
    id: row
    property var field: ({})
    property string value
    property string problem
    signal changed(string value)

    readonly property string tag: field.kind ? field.kind.tag : ""
    readonly property string label: Api.text(field.label)
    readonly property string help: field.help ? Api.text(field.help) : ""
    readonly property string placeholder: field.placeholder ? Api.text(field.placeholder) : ""
    readonly property var options: field.kind ? field.kind.options || [] : []

    Layout.fillWidth: true
    spacing: 0

    Loader {
        Layout.fillWidth: true
        sourceComponent: row.tag === "FIELD_KIND_TAG_TOGGLE" ? toggle
            : row.tag === "FIELD_KIND_TAG_NOTE" ? note
            : row.tag === "FIELD_KIND_TAG_DIRECTORY" ? directory
            : row.tag === "FIELD_KIND_TAG_DIRECTORIES" ? directories
            : (row.tag === "FIELD_KIND_TAG_CHOICE" || row.tag === "FIELD_KIND_TAG_RADIO") && !row.field.kind.custom ? choice
            : text
    }

    RowLayout {
        Layout.leftMargin: 20
        Layout.bottomMargin: 10
        visible: row.problem.length > 0
        spacing: 6
        Icon {
            name: "error"
            size: 16
            color: Theme.error
        }
        Text {
            Layout.fillWidth: true
            text: row.problem
            color: Theme.error
            font.pixelSize: Theme.font.smaller
            wrapMode: Text.Wrap
        }
    }

    Component {
        id: toggle
        SettingSwitch {
            title: row.label
            subtitle: row.help
            value: row.value === "true"
            onToggled: value => row.changed(value ? "true" : "false")
        }
    }

    Component {
        id: note
        Text {
            leftPadding: 20
            rightPadding: 20
            topPadding: 12
            bottomPadding: 12
            text: row.help || row.label
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.normal
            wrapMode: Text.Wrap
        }
    }

    Component {
        id: choice
        SettingChoice {
            title: row.label
            subtitle: row.help
            value: row.value
            options: {
                const list = row.options.map(option => ({
                    value: option.value,
                    label: option.unavailable && option.unavailable.value
                        ? Api.text(option.label) + " (" + Api.text(option.unavailable) + ")"
                        : Api.text(option.label)
                }))
                if (!list.some(option => option.value === row.value))
                    list.unshift({ value: row.value, label: qsTr("Choose") })
                return list
            }
            onChosen: value => row.changed(value)
        }
    }

    Component {
        id: text
        SettingRow {
            title: row.label
            subtitle: row.help
            TextInputField {
                id: input
                Layout.preferredWidth: 280
                text: row.value
                placeholder: row.placeholder
                secret: row.tag === "FIELD_KIND_TAG_SECRET"
                onEdited: value => row.changed(value)
            }
            IconButton {
                id: pick
                visible: row.options.length > 0
                icon: "expand_more"
                size: 36
                onClicked: Nav.menu(row.options.map(option => ({ label: Api.text(option.label), action: () => row.changed(option.value) })), pick, 0, pick.height)
            }
        }
    }

    Component {
        id: directory
        SettingRow {
            title: row.label
            subtitle: row.value || qsTr("None")
            TextButton {
                kind: "tonal"
                text: qsTr("Choose")
                onClicked: folderDialog.open()
            }
            FolderDialog {
                id: folderDialog
                onAccepted: row.changed(decodeURIComponent(selectedFolder.toString().replace(/^file:\/\//, "")))
            }
        }
    }

    Component {
        id: directories
        ColumnLayout {
            id: list
            readonly property var paths: {
                try {
                    return JSON.parse(row.value || "[]")
                } catch (error) {
                    return []
                }
            }
            function store(paths) {
                row.changed(JSON.stringify(paths))
            }
            spacing: 0
            SettingRow {
                title: row.label
                subtitle: list.paths.length === 0 ? qsTr("No folders yet") : row.help
                TextButton {
                    kind: "tonal"
                    icon: "add"
                    text: qsTr("Add Folder")
                    onClicked: addDialog.open()
                }
            }
            Repeater {
                model: list.paths
                delegate: RowLayout {
                    required property string modelData
                    Layout.fillWidth: true
                    Layout.leftMargin: 20
                    Layout.rightMargin: 12
                    spacing: 12
                    Icon {
                        name: "folder"
                        size: 20
                        color: Theme.m3onSurfaceVariant
                    }
                    Text {
                        Layout.fillWidth: true
                        text: modelData
                        color: Theme.m3onSurface
                        font.pixelSize: Theme.font.normal
                        elide: Text.ElideMiddle
                    }
                    IconButton {
                        icon: "close"
                        size: 32
                        tip: qsTr("Remove")
                        onClicked: list.store(list.paths.filter(path => path !== modelData))
                    }
                }
            }
            FolderDialog {
                id: addDialog
                onAccepted: {
                    const path = decodeURIComponent(selectedFolder.toString().replace(/^file:\/\//, ""))
                    if (list.paths.indexOf(path) < 0)
                        list.store(list.paths.concat([path]))
                }
            }
        }
    }
}
