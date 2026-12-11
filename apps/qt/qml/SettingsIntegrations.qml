import QtQuick
import QtQuick.Layouts

/// The services Kopuz reports to, such as Discord and the scrobblers, each with its own form.
SettingsPane {
    id: pane
    property var integrations: []

    Component.onCompleted: load()
    Connections {
        target: Store
        function onConfigViewChanged() { pane.load() }
    }
    function load() {
        Api.call("GetIntegrations", {}, reply => pane.integrations = reply.integrations || [], () => {})
    }

    Repeater {
        model: pane.integrations
        delegate: IntegrationCard {
            required property var modelData
            integration: modelData
            onChanged: pane.load()
        }
    }
}
