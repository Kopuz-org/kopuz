import QtQuick
import QtQuick.Layouts

SettingsPane {
    id: pane
    property var integrations: []
    // Keyed by id, since a card rebuilt after each save loses the focus.
    readonly property string ids: JSON.stringify(integrations.map(item => item.id))
    property string failure
    property bool reading: false
    property bool reload: false
    readonly property bool editing: {
        for (let i = 0; i < cards.count; i++) {
            const card = cards.itemAt(i)
            if (card && (card.dirty || card.saving)) return true
        }
        return false
    }

    Component.onCompleted: load()
    Connections {
        target: Store
        function onConfigViewChanged() { pane.load() }
    }
    function load() {
        if (reading || editing) {
            reload = true
            return
        }
        reload = false
        reading = true
        failure = ""
        Api.call("GetIntegrations", {}, reply => {
            if (!pane) return
            pane.reading = false
            const rows = reply.integrations || []
            if (!pane.editing && JSON.stringify(rows) !== JSON.stringify(pane.integrations))
                pane.integrations = rows
            if (pane.reload && !pane.editing) pane.load()
        }, error => {
            if (!pane) return
            pane.reading = false
            pane.failure = error.message || Api.t("settings_read_failed")
        })
    }
    onEditingChanged: if (!editing && reload) Qt.callLater(load)
    Timer {
        interval: 5000
        repeat: true
        running: pane.visible && pane.enabled && Store.connected && !pane.failure
        onTriggered: if (!pane.reading && !pane.editing) pane.load()
    }
    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: pane.reading && !pane.integrations.length
        size: Theme.toolbarButton
    }
    EmptyState {
        objectName: "integrationsFailed"
        Layout.alignment: Qt.AlignHCenter
        visible: !!pane.failure
        title: Api.t("settings_read_failed")
        detail: pane.failure
        error: true
        onAction: pane.load()
    }
    Repeater {
        id: cards
        model: JSON.parse(pane.ids)
        delegate: IntegrationCard {
            required property var modelData
            objectName: "integration." + modelData
            integration: pane.integrations.find(item => item.id === modelData) || ({})
            onChanged: pane.load()
        }
    }

    IntegrationPanels {
        live: pane.integrations.some(item => item.configured && item.id.startsWith("plugin:"))
    }

    RadioRegistries {}
}
