import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: panels
    property var list: []
    Layout.fillWidth: true
    spacing: 20

    Component.onCompleted: load()
    function load() {
        Api.call("GetIntegrationPanels", {}, reply => panels.list = reply.panels || [], () => {})
    }
    Timer {
        interval: 5000
        repeat: true
        running: panels.visible && panels.list.length > 0
        onTriggered: panels.load()
    }

    function act(panel, section, control, value, text) {
        Api.call("ActOnIntegration", { id: panel.id, section: section.key, control: control.key, value: value || 0, text: text || "" }, () => panels.load())
    }

    Repeater {
        model: panels.list
        delegate: ColumnLayout {
            id: panel
            required property var modelData
            Layout.fillWidth: true
            spacing: 12

            Repeater {
                model: panel.modelData.sections || []
                delegate: SettingsCard {
                    id: section
                    required property var modelData
                    title: Api.text(panel.modelData.name) + (modelData.title ? " · " + modelData.title : "")

                    Repeater {
                        model: section.modelData.controls || []
                        delegate: Loader {
                            required property var modelData
                            Layout.fillWidth: true
                            property var control: modelData
                            sourceComponent: {
                                switch (modelData.kind ? modelData.kind.tag : "") {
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
                                    title: control.label
                                    subtitle: control.text || ""
                                }
                            }
                            Component {
                                id: meter
                                SettingRow {
                                    title: control.label
                                    LinearProgress {
                                        Layout.preferredWidth: 200
                                        value: Math.max(0, Math.min(1, control.value || 0))
                                    }
                                }
                            }
                            Component {
                                id: button
                                SettingRow {
                                    title: control.text || ""
                                    TextButton {
                                        kind: "tonal"
                                        text: control.label
                                        onClicked: panels.act(panel.modelData, section.modelData, control)
                                    }
                                }
                            }
                            Component {
                                id: toggle
                                SettingSwitch {
                                    title: control.label
                                    subtitle: control.text || ""
                                    value: (control.value || 0) > 0.5
                                    onToggled: value => panels.act(panel.modelData, section.modelData, control, value ? 1 : 0)
                                }
                            }
                            Component {
                                id: slider
                                SettingSlider {
                                    title: control.label
                                    from: control.kind.min || 0
                                    to: control.kind.max || 1
                                    step: control.kind.step || 0.01
                                    value: control.value || 0
                                    onCommitted: value => panels.act(panel.modelData, section.modelData, control, value)
                                }
                            }
                            Component {
                                id: choice
                                SettingChoice {
                                    title: control.label
                                    value: control.text
                                    options: (control.kind.options || []).map(option => ({ value: option.value, label: Api.text(option.label) }))
                                    onChosen: value => panels.act(panel.modelData, section.modelData, control, 0, value)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
