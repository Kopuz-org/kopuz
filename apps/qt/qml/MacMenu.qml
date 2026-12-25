import QtQuick
import Qt.labs.platform as Platform

Platform.MenuBar {
    id: bar
    readonly property bool ready: Store.connected && !bar.window.setupOpen
    // The menu bar outlives a closed window, where nothing it opened would show.
    function show(id) {
        bar.window.reopen()
        Commands.run(id)
    }

    Platform.Menu {
        title: Api.t("edit")
        Platform.MenuItem {
            text: Api.t("settings")
            role: Platform.MenuItem.PreferencesRole
            onTriggered: {
                bar.window.reopen()
                Nav.go("settings")
            }
        }
        Platform.MenuItem { text: Api.t("undo"); enabled: !!bar.window.activeFocusItem?.canUndo; onTriggered: bar.window.activeFocusItem.undo() }
        Platform.MenuItem { text: Api.t("redo"); enabled: !!bar.window.activeFocusItem?.canRedo; onTriggered: bar.window.activeFocusItem.redo() }
        Platform.MenuSeparator {}
        Platform.MenuItem { text: Api.t("cut"); enabled: !!bar.window.activeFocusItem?.selectedText && !bar.window.activeFocusItem.readOnly; onTriggered: bar.window.activeFocusItem.cut() }
        Platform.MenuItem { text: Api.t("copy"); enabled: !!bar.window.activeFocusItem?.selectedText; onTriggered: bar.window.activeFocusItem.copy() }
        Platform.MenuItem { text: Api.t("paste"); enabled: !!bar.window.activeFocusItem?.canPaste; onTriggered: bar.window.activeFocusItem.paste() }
        Platform.MenuItem { text: Api.t("select_all"); enabled: !!bar.window.activeFocusItem?.selectAll; onTriggered: bar.window.activeFocusItem.selectAll() }
    }
    Platform.Menu {
        title: Api.t("view")
        Platform.MenuItem { text: Api.t("command_palette"); enabled: bar.ready; onTriggered: bar.show("app.palette") }
        Platform.MenuSeparator {}
        Platform.MenuItem { text: Api.t("mac_show_up_next"); enabled: bar.ready; onTriggered: bar.show("view.queue") }
        Platform.MenuItem { text: Api.t("mac_show_lyrics"); enabled: bar.ready; onTriggered: bar.show("view.lyrics") }
        Platform.MenuItem { text: Api.t("now_playing"); enabled: bar.ready; onTriggered: bar.show("view.fullscreen") }
        Platform.MenuItem { text: Api.t("mini_player"); enabled: bar.ready; onTriggered: Commands.run("view.mini_player") }
        Platform.MenuSeparator {}
        Platform.MenuItem { text: Api.t("zoom_in"); enabled: !UiPrefs.locked(Nav.nowPlaying ? "playerZoom" : "scale"); onTriggered: Commands.run("view.zoom_in") }
        Platform.MenuItem { text: Api.t("zoom_out"); enabled: !UiPrefs.locked(Nav.nowPlaying ? "playerZoom" : "scale"); onTriggered: Commands.run("view.zoom_out") }
        Platform.MenuItem { text: Api.t("zoom_reset"); enabled: !UiPrefs.locked(Nav.nowPlaying ? "playerZoom" : "scale"); onTriggered: Commands.run("view.zoom_reset") }
        Platform.MenuSeparator {}
        Platform.MenuItem { text: Api.t("menu_toggle_full_screen"); onTriggered: Nav.fullScreenRequested() }
    }
    Platform.Menu {
        title: Api.t("menu_window")
        Platform.MenuItem { text: Api.t("close"); shortcut: StandardKey.Close; onTriggered: bar.window.close() }
        Platform.MenuItem { text: Api.t("minimize"); shortcut: "Ctrl+M"; onTriggered: bar.window.showMinimized() }
        Platform.MenuItem { text: Api.t("menu_zoom"); onTriggered: bar.window.toggleMaximized() }
    }
}
