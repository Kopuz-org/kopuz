import QtQuick

IconButton {
    readonly property bool available: UiPrefs.values.pins || UiPrefs.values.playlists
    visible: available
    objectName: "libraryToggle"
    size: Theme.toolbarButton
    icon: "playlist"
    toggle: true
    checked: !!Window.window?.libraryVisible
    tip: Api.t("toggle_playlists_panel") + "  Ctrl+B"
    onClicked: Window.window.toggleLibrary()
}
