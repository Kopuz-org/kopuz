pragma Singleton
import QtQuick
import Kopuz

Item {
    id: plugins
    visible: false

    property var actions: []
    property var panels: []

    signal catalogChanged()

    function load() {
        Api.retryRead("GetPluginActions", {}, reply => plugins.actions = reply.actions || [])
        Api.retryRead("GetPluginPanels", {}, reply => plugins.panels = reply.panels || [])
    }

    function actionsFor(place) {
        return actions.filter(action => (action.places || []).indexOf(place) >= 0)
    }

    function panelsFor(place) {
        return panels.filter(panel => (panel.places || []).indexOf(place) >= 0)
    }

    function menuEntries(place, target) {
        const list = actionsFor(place)
        if (list.length === 0)
            return []
        return [{ divider: true }].concat(list.map(action => ({
            label: action.ask ? action.label + "…" : action.label,
            icon: "extension", plugin: action.plugin, pluginId: action.id,
            action: () => plugins.run(action, target)
        })))
    }

    function runPanel(plugin, id, target) {
        const action = actions.find(item => item.plugin === plugin && item.id === id)
        if (!action) {
            console.warn("Panel action unavailable", plugin, id)
            return
        }
        run(action, target)
    }

    function run(action, target, input) {
        if (action.ask && input === undefined) {
            Nav.prompt({ title: action.label, icon: "extension", placeholder: action.ask, confirm: Api.t("mac_run"), input: true,
                done: text => run(action, target, text) })
            return
        }
        const request = { plugin: action.plugin, id: action.id, trackKeys: target.tracks || [] }
        if (target.album)
            request.albumId = target.album
        if (target.artist)
            request.artistKey = target.artist
        if (input !== undefined)
            request.input = input
        Api.call("RunPluginAction", request, answer => {
            if (answer.message)
                Store.raise(answer.message)
        })
    }

    readonly property int pluginGeneration: Store.generation("TABLE_PLUGINS")
    onPluginGenerationChanged: if (pluginGeneration > 0) load()

    Connections {
        target: Store
        function onConnectedChanged() { if (Store.connected) plugins.load() }
        function onConfigViewChanged() { plugins.load() }
    }
}
