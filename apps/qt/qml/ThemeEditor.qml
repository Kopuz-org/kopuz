pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic as Controls
import QtQuick.Dialogs as Native

Dialog {
    id: editor
    objectName: "themeEditor"
    title: Api.t("theme_editor") + (draft.dirty ? " •" : "")
    width: Math.min(Theme.font.normal * 76, (parent?.width || 0) / Desktop.uiScale - Theme.spacing.extraLarge * 2)
    closePolicy: draft.dirty || ThemeLibrary.busy ? Controls.Popup.NoAutoClose
                                                : Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutside
    readonly property alias model: draft
    readonly property bool split: availableWidth >= Theme.font.normal * 58

    function start(id) {
        draft.preview = false
        draft.load(id || (ThemeLibrary.saved[Theme.themeName] ? Theme.themeName : ""))
        author.text = ""
        about.text = ""
        open()
        Qt.callLater(() => editor.reveal(top))
    }
    function leave() {
        if (!ThemeLibrary.busy) draft.discardThen(() => editor.close())
    }
    function choose(token) {
        picker.token = token
        picker.selectedColor = token === "seed" ? draft.seed : draft.vars[token]
        picker.open()
    }
    property bool publishing: false
    function publish() {
        if (publishing || !author.text.trim() || !draft.name.trim()) return
        publishing = true
        Api.call("SubmitCommunityTheme",{name:draft.name.trim(),author:author.text.trim(),
            description:about.text.trim(),vars:draft.vars}, () => {
                publishing = false
                draft.report(Api.t("theme_share_published"))
            }, error => {
                publishing = false
                draft.report(error.message, true)
            })
    }
    ThemeDraft { id: draft; opened: editor.opened }
    Binding {
        target: Theme
        property: "preview"
        value: editor.opened && draft.preview ? draft.vars : null
    }
    Shortcut {
        sequence: "Escape"
        enabled: editor.opened && draft.dirty && Nav.openPopups === 1 && !picker.visible
        onActivated: editor.leave()
    }
    Native.ColorDialog {
        id: picker
        property string token
        title: token ? Api.t(token === "seed" ? "theme_seed_color" : token) : ""
        onAccepted: draft.change(token,selectedColor.toString())
    }

    GridLayout {
        id: top
        Layout.fillWidth: true
        enabled: !ThemeLibrary.busy
        columns: editor.split ? 2 : 1
        columnSpacing: Theme.spacing.extraLarge
        rowSpacing: Theme.spacing.normal
        ColumnLayout {
            Layout.alignment: Qt.AlignTop
            Layout.preferredWidth: editor.split ? Theme.font.normal * 15 : -1
            Layout.fillWidth: !editor.split
            spacing: Theme.spacing.small
            TextButton {
                Layout.fillWidth: true
                kind: "tonal"
                icon: "add"
                text: Api.t("new_theme")
                onClicked: draft.discardThen(() => draft.load(""))
            }
            Dropdown {
                visible: !editor.split && draft.saved.length > 0
                Layout.fillWidth: true
                text: ThemeLibrary.saved[draft.selected]?.name || Api.t("theme_group_custom")
                onClicked: Nav.menu(draft.saved.map(key => ({
                    label: ThemeLibrary.saved[key].name || key, checked:key === draft.selected,
                    action:() => draft.discardThen(() => draft.load(key))
                })),this,0,height)
            }
            Repeater {
                model: editor.split ? draft.saved : []
                delegate: TextButton {
                    required property string modelData
                    Layout.fillWidth: true
                    kind: modelData === draft.selected ? "tonal" : "text"
                    toggle: Theme.material
                    checked: modelData === draft.selected
                    text: ThemeLibrary.saved[modelData]?.name || modelData
                    onClicked: draft.discardThen(() => draft.load(modelData))
                }
            }
        }
        ColumnLayout {
            id: fields
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.alignment: Qt.AlignTop
            spacing: Theme.spacing.normal

            RowLayout {
                readonly property string lockText: Store.lockFor("customThemes") || Store.lockFor("theme") || (Theme.source !== "palette" ? UiPrefs.lockFor("themeSource") : "")
                visible: !!lockText
                Layout.fillWidth: true
                spacing: 6
                Icon { name: "lock"; size: 16; color: Theme.m3onSurfaceVariant }
                AppText {
                    Layout.fillWidth: true
                    text: parent.lockText
                    color: Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.smaller
                    wrapMode: Text.Wrap
                }
            }

            Heading { text: Api.t("theme_name") + (draft.dirty ? " •" : "") }
            TextInputField {
                id: titleField
                objectName: "themeName"
                Layout.fillWidth: true
                text: draft.name
                placeholder: Api.t("my_custom_theme")
                onEdited: value => draft.name = value
            }
            AppText { visible: draft.missingName; text: Api.t("theme_name_required"); color: Theme.error }
            Heading { text: Api.t("theme_quick_start") }
            GridLayout {
                Layout.fillWidth: true
                columns: fields.width > Theme.font.normal * 39 ? 3 : 1
                columnSpacing: Theme.spacing.normal
                ThemeColor {
                    draft: editor.model
                    token: "seed"
                    onPick: editor.choose(token)
                }
                Row {
                    Layout.alignment: Qt.AlignBottom
                    visible: Theme.material
                    spacing: 2
                    TextButton {
                        connected: true
                        first: true
                        toggle: true
                        checked: draft.dark
                        kind: "tonal"
                        text: Api.t("theme_group_dark")
                        onClicked: draft.dark = true
                    }
                    TextButton {
                        connected: true
                        last: true
                        toggle: true
                        checked: !draft.dark
                        kind: "tonal"
                        text: Api.t("theme_group_light")
                        onClicked: draft.dark = false
                    }
                }
                Row {
                    Layout.alignment: Qt.AlignBottom
                    visible: !Theme.material
                    spacing: Theme.unit
                    Chip { text: Api.t("theme_group_dark"); selected: draft.dark; onClicked: draft.dark = true }
                    Chip { text: Api.t("theme_group_light"); selected: !draft.dark; onClicked: draft.dark = false }
                }
                TextButton {
                    Layout.alignment: Qt.AlignBottom
                    text: Api.t("theme_generate")
                    onClicked: draft.generate(draft.seed,false)
                }
            }
            Flow {
                Layout.fillWidth: true
                spacing: Theme.spacing.small
                Dropdown {
                    id: presets
                    text: Api.t("theme_from_preset")
                    onClicked: Nav.menu(Palettes.order.map(key => ({
                        label:Palettes.label(key), action:() => draft.colors(Palettes.named[key])
                    })),presets,0,height)
                }
                TextButton {
                    kind: "tonal"
                    text: Api.t("theme_from_image")
                    onClicked: Nav.fileRequested({title:text, nameFilters:[Api.t("choose_image") + " (*.png *.jpg *.jpeg *.webp *.bmp)"],
                                                  done:path => draft.image(path)})
                }
                TextButton {
                    kind: "tonal"
                    text: Api.t("theme_from_cover")
                    disabled: !draft.cover?.source
                    onClicked: draft.generate(draft.cover.source,true)
                }
            }
            RowLayout {
                Layout.fillWidth: true
                Heading { text: Api.t("preview") + (draft.dirty ? " •" : "") }
                AppText { text: Api.t("theme_live_preview"); color: Theme.m3onSurfaceVariant }
                Switch {
                    label: Api.t("theme_live_preview")
                    checked: draft.preview
                    onToggled: value => draft.preview = value
                }
            }
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: sample.implicitHeight + Theme.spacing.large * 2
                radius: Theme.material ? Theme.corner(28) : Theme.rounding.large
                color: draft.vars.bg
                border.width: 1
                border.color: draft.vars.surface
                RowLayout {
                    id: sample
                    anchors.fill: parent
                    anchors.margins: Theme.spacing.large
                    spacing: Theme.spacing.larger
                    Rectangle {
                        implicitWidth: Theme.toolbarButton
                        implicitHeight: implicitWidth
                        radius: Theme.rounding.small
                        color: draft.vars.raised
                        Icon { anchors.centerIn: parent; name: "note"; color: draft.vars.accent }
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        AppText {
                            Layout.fillWidth: true
                            text: draft.name || Api.t("my_custom_theme")
                            color: draft.vars.text
                            font.weight: Theme.weighted(Font.DemiBold, Theme.font.normal)
                            elide: Text.ElideRight
                        }
                        AppText { text: Api.t("text-muted"); color: draft.vars["text-muted"] }
                        Rectangle {
                            Layout.fillWidth: true
                            implicitHeight: Theme.unit
                            radius: height / 2
                            color: draft.vars.surface
                            Rectangle { width: parent.width * 0.4; height: parent.height; radius: parent.radius; color: draft.vars.progress }
                        }
                    }
                    Icon { name: "play"; color: draft.vars.highlight; size: Theme.spacing.extraLarge }
                }
            }
            AppText {
                objectName: "contrastWarning"
                Layout.fillWidth: true
                visible: draft.ratio < 4.5
                text: Api.t("theme_contrast_low",{ratio:draft.ratio.toFixed(1)})
                color: Theme.warning
                wrapMode: Text.Wrap
            }
            Heading { objectName: "themeColors"; text: Api.t("colors") + (draft.dirty ? " •" : "") }
            GridLayout {
                Layout.fillWidth: true
                columns: fields.width >= Theme.font.normal * 39 ? 2 : 1
                columnSpacing: Theme.spacing.large
                rowSpacing: Theme.spacing.normal
                Repeater {
                    model: draft.keys
                    delegate: ThemeColor {
                        required property string modelData
                        draft: editor.model
                        token: modelData
                        onPick: editor.choose(token)
                    }
                }
            }
            Flow {
                Layout.fillWidth: true
                spacing: Theme.material ? Theme.spacing.small : Theme.unit
                Row {
                    spacing: Theme.material ? 2 : Theme.unit
                    TextButton {
                        kind: "tonal"
                        connected: Theme.material
                        first: true
                        text: Api.t("duplicate")
                        onClicked: draft.duplicate()
                    }
                    TextButton {
                        kind: "tonal"
                        connected: Theme.material
                        text: Api.t("export")
                        onClicked: Nav.fileRequested({title:text,name:draft.fileName,save:true,
                            nameFilters:[Api.t("ui_style_kopuz") + " (*.kopuz-theme.json)"],done:path => draft.exportTo(path)})
                    }
                    TextButton {
                        kind: "tonal"
                        connected: Theme.material
                        last: true
                        text: Api.t("import")
                        onClicked: Nav.fileRequested({title:text,nameFilters:[Api.t("qt_json_format") + " (*.json)"],done:path => draft.importFrom(path)})
                    }
                }
                TextButton {
                    kind: "text"
                    visible: !!draft.selected
                    disabled: ThemeLibrary.locked
                    text: Api.t("delete")
                    onClicked: draft.remove()
                }
            }
            Heading { text: Api.t("theme_share_marketplace") }
            TextInputField { id: author; Layout.fillWidth: true; placeholder: Api.t("theme_share_author_placeholder") }
            TextInputField { id: about; Layout.fillWidth: true; placeholder: Api.t("theme_share_description_placeholder") }
            TextButton {
                text: Api.t("theme_share_publish")
                disabled: editor.publishing || !draft.name.trim() || !author.text.trim()
                onClicked: editor.publish()
            }
        }
    }
    actions: [
        AppText {
            objectName: "themeStatus"
            visible: draft.status.length > 0
            height: Math.max(implicitHeight, Theme.toolbarButton)
            width: Math.min(implicitWidth, editor.availableWidth)
            verticalAlignment: Text.AlignVCenter
            text: draft.status
            color: draft.failed ? Theme.error : Theme.m3onSurfaceVariant
            wrapMode: Text.Wrap
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        },
        TextButton { kind: "text"; text: Api.t("close"); disabled: ThemeLibrary.busy; onClicked: editor.leave() },
        TextButton { kind: "tonal"; text: Api.t("theme_reset"); visible: draft.dirty; onClicked: draft.reset() },
        TextButton {
            text: Api.t("save_theme")
            disabled: ThemeLibrary.busy || ThemeLibrary.locked
            onClicked: {
                draft.save()
                if (draft.missingName) {
                    editor.reveal(titleField)
                    titleField.focusInput()
                }
            }
        }
    ]
    component Heading: AppText {
        color: Theme.material ? Theme.primaryText : Theme.m3onSurface
        Layout.fillWidth: true
        Layout.topMargin: Theme.spacing.small
        font.weight: Theme.weighted(Theme.material ? Font.Bold : Font.DemiBold, Theme.font.larger)
        font.pixelSize: Theme.font.larger
    }
}
