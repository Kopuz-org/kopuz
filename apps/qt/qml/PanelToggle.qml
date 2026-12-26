import QtQuick

IconButton {
    readonly property bool available: UiPrefs.panelEnabled && !UiPrefs.values.panelAlwaysVisible
    visible: available
    objectName: visible ? "libraryToggle" : ""
    kind: Theme.material ? "tonal" : "standard"
    size: Theme.toolbarButton
    icon: "playlist"
    toggle: true
    checked: !!Window.window?.libraryVisible
    tip: Api.t("toggle_playlists_panel") + "  " + Commands.keyLabel("Ctrl+B")
    onClicked: Window.window.toggleLibrary()
}
