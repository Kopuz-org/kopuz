import QtQuick
import QtQuick.Layouts

Dialog {
    id: sheet
    icon: "key"
    title: Api.t("keyboard_shortcuts")
    width: Math.min(760, (parent ? parent.width : 800) - 48)

    property string recording: ""
    property var conflict: null
    onClosed: {
        recording = ""
        conflict = null
    }

    function shown(key) {
        return !key.startsWith("Media") && key !== "Back" && key !== "Forward"
    }

    function record(id) {
        conflict = null
        recording = id
        recorder.forceActiveFocus()
    }

    function take(sequence) {
        const owner = Commands.owner(sequence, recording)
        if (owner) {
            conflict = { id: recording, sequence: sequence, owner: owner }
            return
        }
        Commands.bindShortcut(recording, sequence)
        recording = ""
    }

    readonly property var groups: {
        const out = []
        for (const command of Commands.list) {
            let group = out.find(item => item.name === command.group)
            if (!group) {
                group = { name: command.group, commands: [] }
                out.push(group)
            }
            group.commands.push(command)
        }
        return out
    }

    Item {
        id: recorder
        width: 0
        height: 0
        Keys.onShortcutOverride: event => event.accepted = sheet.recording !== ""
        Keys.onPressed: event => {
            if (sheet.recording === "")
                return
            event.accepted = true
            if (event.key === Qt.Key_Escape && event.modifiers === Qt.NoModifier) {
                sheet.recording = ""
                sheet.conflict = null
                return
            }
            const sequence = Commands.sequenceOf(event)
            if (sequence)
                sheet.take(sequence)
        }
    }

    AppText {
        Layout.fillWidth: true
        text: sheet.conflict ? qsTr("%1 already runs “%2”.").arg(Commands.keyLabel(sheet.conflict.sequence)).arg(sheet.conflict.owner.label)
            : sheet.recording ? qsTr("Press the keys for “%1”. Escape cancels.").arg((Commands.get(sheet.recording) || {}).label || "")
            : qsTr("Choose a shortcut to change it, then press the keys you want.")
        color: sheet.conflict ? Theme.error : Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.normal
        wrapMode: Text.Wrap
    }
    RowLayout {
        visible: !!sheet.conflict
        spacing: 8
        TextButton {
            text: qsTr("Use It Here Instead")
            onClicked: {
                Commands.bindShortcut(sheet.conflict.id, sheet.conflict.sequence)
                sheet.conflict = null
                sheet.recording = ""
            }
        }
        TextButton {
            kind: "text"
            text: Api.t("cancel")
            onClicked: {
                sheet.conflict = null
                sheet.recording = ""
            }
        }
    }

    GridLayout {
        Layout.fillWidth: true
        columns: sheet.width > 600 ? 2 : 1
        columnSpacing: 32
        rowSpacing: 18

        Repeater {
            model: sheet.groups
            delegate: ColumnLayout {
                required property var modelData
                Layout.fillWidth: true
                Layout.alignment: Qt.AlignTop
                spacing: 2

                AppText {
                    text: modelData.name
                    color: Theme.primaryText
                    font.pixelSize: Theme.font.normal
                    font.weight: Font.DemiBold
                    Layout.bottomMargin: 4
                }
                Repeater {
                    model: modelData.commands
                    delegate: Item {
                        id: line
                        required property var modelData
                        readonly property var keys: modelData.keys.filter(sheet.shown).slice(0, 2)
                        readonly property bool active: sheet.recording === modelData.id
                        Layout.fillWidth: true
                        implicitHeight: 34

                        Rectangle {
                            anchors.fill: parent
                            radius: Theme.rounding.small
                            color: line.active ? Theme.secondaryContainer : "transparent"
                            StateLayer {
                                radius: parent.radius
                                label: qsTr("Change the shortcut for %1").arg(line.modelData.label)
                                onActivated: sheet.record(line.modelData.id)
                            }
                        }
                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 8
                            anchors.rightMargin: 4
                            spacing: 6
                            AppText {
                                Layout.fillWidth: true
                                text: line.modelData.label
                                color: Theme.m3onSurface
                                font.pixelSize: Theme.font.normal
                                elide: Text.ElideRight
                            }
                            AppText {
                                visible: line.active
                                text: Api.t("shortcuts_recording")
                                color: Theme.m3onSecondaryContainer
                                font.pixelSize: Theme.font.small
                            }
                            AppText {
                                visible: !line.active && line.keys.length === 0
                                text: Api.t("shortcuts_unbound")
                                color: Theme.alpha(Theme.m3onSurfaceVariant, 0.7)
                                font.pixelSize: Theme.font.small
                            }
                            Repeater {
                                model: line.active ? [] : line.keys
                                delegate: Rectangle {
                                    required property string modelData
                                    implicitWidth: keyLabel.implicitWidth + 14
                                    implicitHeight: 24
                                    radius: 6
                                    color: Theme.surfaceContainerHighest
                                    border.width: 1
                                    border.color: Theme.outlineVariant
                                    AppText {
                                        id: keyLabel
                                        anchors.centerIn: parent
                                        text: Commands.keyLabel(modelData)
                                        color: Theme.m3onSurfaceVariant
                                        font.pixelSize: Theme.font.small
                                    }
                                }
                            }
                            IconButton {
                                visible: UiPrefs.values.shortcuts[line.modelData.id] !== undefined
                                icon: "refresh"
                                size: 26
                                focusable: false
                                tip: qsTr("Reset to default")
                                onClicked: Commands.reset(line.modelData.id)
                            }
                        }
                    }
                }
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.alignment: Qt.AlignTop
            spacing: 4
            AppText {
                text: qsTr("Lists")
                color: Theme.primaryText
                font.pixelSize: Theme.font.normal
                font.weight: Font.DemiBold
                Layout.bottomMargin: 4
            }
            Repeater {
                model: [
                    { label: qsTr("Play the focused song"), keys: "Enter" },
                    { label: qsTr("Play it next"), keys: "Shift+Enter" },
                    { label: qsTr("Add it to the queue"), keys: "Ctrl+Enter" },
                    { label: qsTr("Open its menu"), keys: "Menu" },
                    { label: qsTr("Select a range"), keys: "Shift+Click" },
                    { label: qsTr("Add to the selection"), keys: "Ctrl+Click" },
                    { label: qsTr("Select everything"), keys: "Ctrl+A" },
                    { label: qsTr("Clear the selection"), keys: "Escape" }
                ]
                delegate: RowLayout {
                    required property var modelData
                    Layout.fillWidth: true
                    AppText {
                        Layout.fillWidth: true
                        Layout.leftMargin: 8
                        text: modelData.label
                        color: Theme.m3onSurface
                        font.pixelSize: Theme.font.normal
                    }
                    AppText {
                        text: Commands.keyLabel(modelData.keys)
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.small
                    }
                }
            }
        }
    }

    actions: [
        TextButton {
            kind: "text"
            text: qsTr("Reset All")
            visible: Object.keys(UiPrefs.values.shortcuts).length > 0
            onClicked: Commands.reset("")
        },
        TextButton { text: Api.t("done_editing"); onClicked: sheet.close() }
    ]
}
