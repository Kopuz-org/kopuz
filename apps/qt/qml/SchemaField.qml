import QtQuick
import QtQuick.Dialogs
import QtQuick.Layouts

ColumnLayout {
    id: row
    property var field: ({})
    property string value
    property string problem
    property bool savedSecret: field.placeholder?.value === "secret_saved"
    signal changed(string value)
    signal drafted(string value)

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
            : row.tag === "FIELD_KIND_TAG_RADIO" ? radio
            : row.tag === "FIELD_KIND_TAG_CHOICE" && !row.field.kind.custom ? choice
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
        AppText {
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
            lockKey: row.field.configKey || ""
            value: row.value === "true"
            onToggled: value => row.changed(value ? "true" : "false")
        }
    }

    Component {
        id: note
        AppText {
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
        id: radio
        SettingRow {
            title: row.label
            subtitle: row.help
            lockKey: row.field.configKey || ""
            Flow {
                Layout.fillWidth: true
                Layout.preferredWidth: Theme.font.normal * 18
                spacing: Theme.unit
                Repeater {
                    model: row.options
                    delegate: Chip {
                        required property var modelData
                        objectName: "option." + modelData.value
                        text: Api.text(modelData.label)
                        width: Math.min(implicitWidth, parent.width)
                        enabled: !modelData.unavailable?.value
                        opacity: enabled ? 1 : 0.38
                        selected: row.value === modelData.value
                        onClicked: row.changed(modelData.value)
                    }
                }
            }
        }
    }

    Component {
        id: choice
        SettingChoice {
            title: row.label
            subtitle: row.help
            lockKey: row.field.configKey || ""
            value: row.value
            options: {
                const list = row.options.map(option => ({
                    value: option.value,
                    disabled: !!(option.unavailable && option.unavailable.value),
                    label: option.unavailable && option.unavailable.value
                        ? Api.text(option.label) + " (" + Api.text(option.unavailable) + ")"
                        : Api.text(option.label)
                }))
                if (!list.some(option => option.value === row.value))
                    list.unshift({ value: row.value, label: Api.t("choose") })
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
            lockKey: row.field.configKey || ""
            TextInputField {
                id: input
                objectName: "field." + row.field.key
                Layout.preferredWidth: Theme.font.normal * 16
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                text: row.value
                placeholder: row.savedSecret ? "" : row.placeholder
                secret: row.tag === "FIELD_KIND_TAG_SECRET"
                onEdited: value => row.drafted(value)
                onCommitted: value => {
                    if (value !== row.value) row.changed(value)
                    text = Qt.binding(() => row.value)
                }
                Connections {
                    target: row
                    function onValueChanged() {
                        if (!input.activeFocus && input.text !== row.value)
                            input.text = row.value
                    }
                }
            }
            AppText {
                objectName: "saved." + row.field.key
                visible: input.secret && row.savedSecret && !input.text
                text: Api.t("secret_saved")
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.small
            }
            IconButton {
                tip: Api.t("choose")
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
            subtitle: row.value || Api.t("library_group_none")
            lockKey: row.field.configKey || ""
            TextButton {
                kind: "tonal"
                text: Api.t("choose")
                onClicked: folderDialog.open()
            }
            FolderDialog {
                id: folderDialog
                onAccepted: row.changed(Api.localPath(selectedFolder))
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
                id: dirHeader
                title: row.label
                subtitle: list.paths.length === 0 ? Api.t("no_folders_yet") : row.help
                lockKey: row.field.configKey || ""
                TextButton {
                    kind: "tonal"
                    icon: "add"
                    text: Api.t("add_folder")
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
                    AppText {
                        Layout.fillWidth: true
                        text: modelData
                        color: Theme.m3onSurface
                        font.pixelSize: Theme.font.normal
                        elide: Text.ElideMiddle
                    }
                    IconButton {
                        icon: "close"
                        size: 32
                        disabled: dirHeader.inactive
                        tip: Api.t("remove")
                        onClicked: list.store(list.paths.filter(path => path !== modelData))
                    }
                }
            }
            FolderDialog {
                id: addDialog
                onAccepted: {
                    const path = Api.localPath(selectedFolder)
                    if (list.paths.indexOf(path) < 0)
                        list.store(list.paths.concat([path]))
                }
            }
        }
    }
}
