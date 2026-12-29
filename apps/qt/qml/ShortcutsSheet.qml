import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic as Controls

Dialog {
    id: sheet
    icon: "key"
    title: Api.t("keyboard_shortcuts")
    width: Math.min(760, (parent ? parent.width / Desktop.uiScale : 800) - 48)
    closePolicy: recording ? Controls.Popup.NoAutoClose : Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutside

    property string recording: ""
    property var conflict: null
    property int cursor: 0
    readonly property string current: commands[cursor]?.id || ""
    readonly property var groups: {
        const out = []
        for (const command of Commands.defaults) {
            if (Nav.shortcutQuery && !command.label.toLowerCase().includes(Nav.shortcutQuery))
                continue
            let group = out.find(item => item.name === command.group)
            if (!group) {
                group = { name: command.group, commands: [] }
                out.push(group)
            }
            group.commands.push(command)
        }
        return out
    }
    readonly property var commands: groups.reduce((items, group) => items.concat(group.commands), [])

    onOpened: focusRow(0)
    onClosed: {
        recording = ""
        conflict = null
        Nav.shortcutQuery = ""
    }
    function focusRow(index) {
        recording = ""
        conflict = null
        if (!commands.length) return
        cursor = (index + commands.length) % commands.length
        const row = rows.itemAt(cursor)
        if (!row) return
        row.target.forceActiveFocus(Qt.TabFocusReason)
        reveal(row)
    }
    function record(index) {
        if (UiPrefs.locked("shortcuts") || commands[index].fixed || recording === commands[index].id) {
            focusRow(index)
            return
        }
        cursor = index
        conflict = null
        recording = current
        recorder.forceActiveFocus()
    }
    function clearBinding() {
        if (UiPrefs.locked("shortcuts")) return
        Commands.bindShortcut(current, "")
        focusRow(cursor)
    }
    function take(sequence) {
        const owner = Commands.owner(sequence, recording)
        if (owner) {
            conflict = { sequence, owner }
            Qt.callLater(() => { if (sheet.conflict) sheet.reveal(rows.itemAt(sheet.cursor)) })
            return
        }
        Commands.bindShortcut(recording, sequence)
        focusRow(cursor)
    }

    Item {
        id: recorder
        width: 0
        height: 0
        Keys.onShortcutOverride: event => event.accepted = !!sheet.recording
        Keys.onPressed: event => {
            if (!sheet.recording) return
            event.accepted = true
            if (event.isAutoRepeat) return
            if (event.key === Qt.Key_Escape && event.modifiers === Qt.NoModifier) {
                sheet.focusRow(sheet.cursor)
                return
            }
            if (sheet.conflict && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter)) {
                if (sheet.conflict.owner.fixed) return
                Commands.bindShortcut(sheet.current, sheet.conflict.sequence)
                sheet.focusRow(sheet.cursor)
                return
            }
            const sequence = Commands.sequenceOf(event)
            if (sequence) sheet.take(sequence)
        }
    }

    AppText {
        Layout.fillWidth: true
        text: Api.t("shortcuts_editor_hint")
        color: Theme.m3onSurfaceVariant
        wrapMode: Text.Wrap
    }
    RowLayout {
        visible: UiPrefs.locked("shortcuts")
        Layout.fillWidth: true
        spacing: 6
        Icon { name: "lock"; size: 16; color: Theme.m3onSurfaceVariant }
        AppText {
            Layout.fillWidth: true
            text: UiPrefs.lockFor("shortcuts")
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.smaller
            wrapMode: Text.Wrap
        }
    }

    ColumnLayout {
        Layout.fillWidth: true
        spacing: Theme.material ? 2 : Theme.unit / 2
        Repeater {
            id: rows
            model: sheet.commands
            delegate: ColumnLayout {
                id: line
                required property int index
                required property var modelData
                property alias target: target
                readonly property bool active: sheet.recording === modelData.id
                readonly property bool changed: !modelData.fixed && UiPrefs.values.shortcuts[modelData.id] !== undefined
                readonly property bool selected: sheet.cursor === index
                readonly property bool firstInGroup: !index || modelData.group !== sheet.commands[index - 1]?.group
                readonly property bool lastInGroup: index === sheet.commands.length - 1 || modelData.group !== sheet.commands[index + 1]?.group
                readonly property var keys: Commands.get(modelData.id).keys.filter(key =>
                    !key.startsWith("Media") && key !== "Back" && key !== "Forward")
                Layout.fillWidth: true
                spacing: Theme.spacing.small
                AppText {
                    visible: line.firstInGroup
                    text: line.modelData.group
                    color: Theme.primaryText
                    font.weight: Theme.weighted(Theme.material ? Font.Bold : Font.DemiBold, Theme.font.normal)
                    Layout.topMargin: Theme.spacing.normal
                }
                RowLayout {
                    Layout.fillWidth: true
                    spacing: Theme.spacing.small
                    Rectangle {
                        id: rowBg
                        Layout.fillWidth: true
                        implicitHeight: Math.max(Theme.toolbarButton, content.implicitHeight + Theme.spacing.small)
                        readonly property real outer: Theme.corner(16)
                        readonly property real inner: Theme.corner(4)
                        readonly property real activeRadius: Theme.corner(20)
                        readonly property real pressedRadius: Theme.corner(8)
                        radius: !Theme.material ? Theme.rounding.small : line.active ? activeRadius : inner
                        topLeftRadius: !Theme.material ? radius : target.pressed ? pressedRadius : line.active ? activeRadius : line.firstInGroup ? outer : inner
                        topRightRadius: topLeftRadius
                        bottomLeftRadius: !Theme.material ? radius : target.pressed ? pressedRadius : line.active ? activeRadius : line.lastInGroup ? outer : inner
                        bottomRightRadius: bottomLeftRadius
                        color: line.active ? Theme.secondaryContainer : Theme.material ? Theme.surfaceContainer : "transparent"
                        Behavior on color {
                            ColorAnimation {
                                duration: Theme.anim.effects
                                easing.type: Easing.BezierSpline
                                easing.bezierCurve: Theme.curve.effects
                            }
                        }
                        Behavior on topLeftRadius {
                            NumberAnimation {
                                duration: Theme.anim.fastSpatial
                                easing.type: Easing.BezierSpline
                                easing.bezierCurve: Theme.curve.fastSpatial
                            }
                        }
                        Behavior on bottomLeftRadius {
                            NumberAnimation {
                                duration: Theme.anim.fastSpatial
                                easing.type: Easing.BezierSpline
                                easing.bezierCurve: Theme.curve.fastSpatial
                            }
                        }
                        StateLayer {
                            id: target
                            objectName: "command." + line.modelData.id
                            focusable: line.selected || activeFocus
                            disabled: UiPrefs.locked("shortcuts") || !!line.modelData.fixed
                            color: line.active ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                            label: line.modelData.label + " " + line.keys.map(Commands.keyLabel).join(" ")
                            onActivated: sheet.record(line.index)
                            Keys.onDownPressed: sheet.focusRow(line.index + 1)
                            Keys.onUpPressed: sheet.focusRow(line.index - 1)
                            Keys.onDeletePressed: if (!UiPrefs.locked("shortcuts")) sheet.clearBinding()
                        }
                        RowLayout {
                            id: content
                            anchors.fill: parent
                            anchors.leftMargin: Theme.material ? Theme.spacing.large : Theme.spacing.normal
                            anchors.rightMargin: Theme.material ? Theme.spacing.large : Theme.spacing.normal
                            spacing: Theme.spacing.small
                            AppText {
                                Layout.fillWidth: true
                                text: line.modelData.label
                                color: line.active ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                                elide: Text.ElideRight
                            }
                            Rectangle {
                                objectName: "dirty." + line.modelData.id
                                visible: line.changed
                                implicitWidth: Theme.unit
                                implicitHeight: implicitWidth
                                radius: width / 2
                                color: Theme.primaryIndicator
                            }
                            Rectangle {
                                color: Theme.material ? (line.active ? Theme.primary : Theme.surfaceContainerHighest) : "transparent"
                                radius: Theme.material ? Theme.corner(8) : 0
                                implicitWidth: keyText.implicitWidth + (Theme.material ? 14 : 0)
                                implicitHeight: keyText.implicitHeight + (Theme.material ? 6 : 0)
                                AppText {
                                    id: keyText
                                    anchors.centerIn: parent
                                    text: line.active ? Api.t("shortcuts_recording")
                                        : line.keys.length ? line.keys.map(Commands.keyLabel).join("   ") : Api.t("shortcuts_unbound")
                                    color: Theme.material
                                        ? (line.active ? Theme.m3onPrimary : Theme.m3onSurfaceVariant)
                                        : (line.active ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant)
                                    font.pixelSize: Theme.font.small
                                    font.weight: Theme.material ? Font.Medium : Font.Normal
                                }
                            }
                        }
                    }
                    TextButton {
                        objectName: "clear." + line.modelData.id
                        visible: !UiPrefs.locked("shortcuts") && line.selected && !line.modelData.fixed && line.keys.length > 0
                        kind: Theme.material ? "tonal" : "text"
                        text: Api.t("clear")
                        onClicked: sheet.clearBinding()
                    }
                    IconButton {
                        objectName: "reset." + line.modelData.id
                        visible: line.changed && !UiPrefs.locked("shortcuts")
                        icon: "refresh"
                        kind: Theme.material ? "tonal" : "standard"
                        size: Theme.toolbarButton
                        tip: Api.t("theme_reset")
                        onClicked: {
                            Commands.reset(line.modelData.id)
                            sheet.focusRow(line.index)
                        }
                    }
                }
                RowLayout {
                    visible: line.active && !!sheet.conflict
                    Layout.fillWidth: true
                    AppText {
                        Layout.fillWidth: true
                        text: line.active && sheet.conflict ? Api.t("shortcuts_conflict", {
                            key: Commands.keyLabel(sheet.conflict.sequence), command: sheet.conflict.owner.label
                        }) : ""
                        color: Theme.error
                        wrapMode: Text.Wrap
                    }
                    TextButton {
                        objectName: line.active ? "reassign" : ""
                        visible: !sheet.conflict?.owner.fixed
                        text: Api.t("shortcuts_reassign")
                        onClicked: {
                            Commands.bindShortcut(sheet.current, sheet.conflict.sequence)
                            sheet.focusRow(line.index)
                        }
                    }
                    TextButton {
                        kind: "text"
                        text: Api.t("cancel")
                        onClicked: sheet.focusRow(line.index)
                    }
                }
            }
        }
    }

    Rectangle {
        visible: !Nav.shortcutQuery
        Layout.fillWidth: true
        Layout.topMargin: Theme.material ? Theme.spacing.small : 0
        implicitHeight: listShortcuts.implicitHeight + (Theme.material ? Theme.spacing.large * 2 : 0)
        radius: Theme.material ? Theme.corner(20) : 0
        color: Theme.material ? Theme.surfaceContainer : "transparent"
        ColumnLayout {
            id: listShortcuts
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            anchors.leftMargin: Theme.material ? Theme.spacing.large : 0
            anchors.rightMargin: Theme.material ? Theme.spacing.large : 0
            spacing: Theme.material ? 6 : 4
            AppText {
                text: Api.t("qt_lists")
                color: Theme.primaryText
                font.pixelSize: Theme.font.normal
                font.weight: Theme.weighted(Theme.material ? Font.Bold : Font.DemiBold, Theme.font.normal)
                Layout.bottomMargin: 4
            }
            Repeater {
                model: [
                    { label: Api.t("qt_focus"), keys: "Enter" },
                    { label: Api.t("play_next"), keys: "Shift+Enter" },
                    { label: Api.t("add_to_queue"), keys: "Ctrl+Enter" },
                    { label: Api.t("qt_menu"), keys: "Menu" },
                    { label: Api.t("qt_range"), keys: "Shift+Click" },
                    { label: Api.t("qt_extend"), keys: "Ctrl+Click" },
                    { label: Api.t("select_all"), keys: "Ctrl+A" },
                    { label: Api.t("deselect_all_tracks"), keys: "Escape" }
                ]
                delegate: RowLayout {
                    required property var modelData
                    Layout.fillWidth: true
                    AppText {
                        Layout.fillWidth: true
                        Layout.leftMargin: Theme.material ? 0 : 8
                        text: modelData.label
                        color: Theme.m3onSurface
                        font.pixelSize: Theme.font.normal
                    }
                    Rectangle {
                        color: Theme.material ? Theme.surfaceContainerHighest : "transparent"
                        radius: Theme.material ? Theme.corner(8) : 0
                        implicitWidth: listKeyText.implicitWidth + (Theme.material ? 12 : 0)
                        implicitHeight: listKeyText.implicitHeight + (Theme.material ? 4 : 0)
                        AppText {
                            id: listKeyText
                            anchors.centerIn: parent
                            text: Commands.keyLabel(modelData.keys)
                            color: Theme.m3onSurfaceVariant
                            font.pixelSize: Theme.font.small
                        }
                    }
                }
            }
        }
    }

    actions: [
        TextButton {
            kind: Theme.material ? "tonal" : "text"
            text: Api.t("qt_reset")
            visible: !UiPrefs.locked("shortcuts") && Object.keys(UiPrefs.values.shortcuts).length > 0
            onClicked: Commands.reset("")
        },
        TextButton { text: Api.t("done_editing"); onClicked: sheet.close() }
    ]
}
