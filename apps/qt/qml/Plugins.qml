pragma Singleton
import QtQuick

/// What installed plugins add to the window: actions for menus and panels for pages. Reloaded on
/// connect and whenever the configuration changes, which is when plugins come and go.
Item {
    id: plugins
    visible: false

    property var actions: []
    property var panels: []

    /// An action that asks for text first; the window shows the question and calls `run` again.
    signal askRequested(var action, var target)

    function load() {
        Api.call("GetPluginActions", {}, reply => plugins.actions = reply.actions || [], () => {})
        Api.call("GetPluginPanels", {}, reply => plugins.panels = reply.panels || [], () => {})
    }

    function actionsFor(place) {
        return actions.filter(action => (action.places || []).indexOf(place) >= 0)
    }

    function panelsFor(place) {
        return panels.filter(panel => (panel.places || []).indexOf(place) >= 0)
    }

    /// Menu entries for the actions a place offers, under a divider, or none.
    function menuEntries(place, target) {
        const list = actionsFor(place)
        if (list.length === 0)
            return []
        return [{ divider: true }].concat(list.map(action => ({
            label: action.ask ? action.label + "…" : action.label,
            icon: "extension",
            action: () => plugins.run(action, target)
        })))
    }

    /// `target` is `{ tracks, album, artist }`, any of them.
    function run(action, target, input) {
        if (action.ask && input === undefined) {
            askRequested(action, target)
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

    Connections {
        target: Store
        function onConnectedChanged() { if (Store.connected) plugins.load() }
        function onConfigViewChanged() { plugins.load() }
    }
}
