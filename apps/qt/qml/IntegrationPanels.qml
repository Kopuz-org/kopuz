pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: panels
    property bool quick: false
    property bool live: false
    property bool reading: false
    property var list: []
    function quickGroups(all) {
        return all.map(panel => Object.assign({}, panel, { sections: (panel.sections || []).map(section =>
            Object.assign({}, section, { controls: (section.controls || []).filter(control => control.quick) })
        ).filter(section => section.controls.length) })).filter(panel => panel.sections.length)
    }
    Layout.fillWidth: true
    spacing: 20

    Component.onCompleted: load()
    onVisibleChanged: if (visible) load()
    Connections {
        target: Store
        function onConnectedChanged() { if (Store.connected) panels.load() }
        function onConfigSaved() { panels.load() }
    }
    function load() {
        if (reading || !Store.connected) return
        reading = true
        Api.call("GetIntegrationPanels", {}, reply => {
            panels.reading = false
            const groups = panels.quick ? panels.quickGroups(reply.panels || []) : reply.panels || []
            if (JSON.stringify(groups) !== JSON.stringify(panels.list))
                panels.list = groups
        }, () => panels.reading = false)
    }
    readonly property bool hasMeters: list.some(panel => (panel.sections || []).some(section =>
        (section.controls || []).some(control => control.kind?.tag === "PANEL_CONTROL_TAG_METER")))
    Timer {
        id: pollTimer
        objectName: "integrationPollTimer"
        interval: panels.hasMeters && (panels.quick || panels.live) ? 200 : 5000
        repeat: true
        running: Store.connected && panels.visible && panels.enabled && Desktop.showing(panels.Window.window)
            && (panels.hasMeters || !panels.quick)
        onTriggered: panels.load()
    }

    function act(panel, section, control, value, text) {
        Api.call("ActOnIntegration", { id: panel.id, section: section.key, control: control.key, value: value || 0, text: text || "" }, () => panels.load())
    }

    Repeater {
        model: panels.list.length
        delegate: ColumnLayout {
            id: panel
            required property int index
            readonly property var modelData: panels.list[index] || ({})
            Layout.fillWidth: true
            spacing: 12

            Repeater {
                model: panel.modelData.sections?.length || 0
                delegate: SettingsCard {
                    id: section
                    required property int index
                    readonly property var modelData: panel.modelData.sections?.[index] || ({})
                    title: Api.text(panel.modelData.name) + (modelData.title ? " · " + modelData.title : "")

                    Repeater {
                        model: section.modelData.controls?.length || 0
                        delegate: Loader {
                            id: field
                            required property int index
                            Layout.fillWidth: true
                            readonly property var entry: section.modelData.controls?.[index] || ({ label: "", text: "", kind: {} })
                            sourceComponent: {
                                switch (field.entry.kind ? field.entry.kind.tag : "") {
                                case "PANEL_CONTROL_TAG_METER": return meter
                                case "PANEL_CONTROL_TAG_BUTTON": return button
                                case "PANEL_CONTROL_TAG_TOGGLE": return toggle
                                case "PANEL_CONTROL_TAG_SLIDER": return slider
                                case "PANEL_CONTROL_TAG_CHOICE": return choice
                                default: return statusRow
                                }
                            }

                            Component {
                                id: statusRow
                                SettingRow {
                                    title: field.entry.label
                                    subtitle: field.entry.text || ""
                                }
                            }
                            Component {
                                id: meter
                                SettingRow {
                                    title: field.entry.label
                                    LinearProgress {
                                        id: level
                                        Layout.preferredWidth: Theme.font.normal * 8
                                        value: Math.max(0, Math.min(1, field.entry.value || 0))
                                    }
                                    AppText {
                                        Layout.preferredWidth: Theme.font.normal * 3
                                        text: Math.round(level.value * 100) + "%"
                                        color: Theme.m3onSurfaceVariant
                                        horizontalAlignment: Text.AlignRight
                                    }
                                }
                            }
                            Component {
                                id: button
                                SettingRow {
                                    title: field.entry.text || ""
                                    TextButton {
                                        kind: "tonal"
                                        text: field.entry.label
                                        onClicked: panels.act(panel.modelData, section.modelData, field.entry)
                                    }
                                }
                            }
                            Component {
                                id: toggle
                                SettingSwitch {
                                    title: field.entry.label
                                    subtitle: field.entry.text || ""
                                    value: (field.entry.value || 0) > 0.5
                                    onToggled: value => panels.act(panel.modelData, section.modelData, field.entry, value ? 1 : 0)
                                }
                            }
                            Component {
                                id: slider
                                SettingSlider {
                                    title: field.entry.label
                                    from: field.entry.kind.min || 0
                                    to: field.entry.kind.max ?? 1
                                    step: field.entry.kind.step || 0.01
                                    value: field.entry.value || 0
                                    onCommitted: value => panels.act(panel.modelData, section.modelData, field.entry, value)
                                }
                            }
                            Component {
                                id: choice
                                SettingChoice {
                                    title: field.entry.label
                                    value: field.entry.text
                                    options: (field.entry.kind.options || []).map(option => ({ value: option.value, label: Api.text(option.label) }))
                                    onChosen: value => panels.act(panel.modelData, section.modelData, field.entry, 0, value)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
