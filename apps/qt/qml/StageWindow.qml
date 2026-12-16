import QtQuick

Window {
    id: stage
    property var hostScreen
    title: Api.t("player_on_other_display")
    color: Theme.surface
    flags: Qt.Window | Qt.FramelessWindowHint
    transientParent: null

    function toggle() {
        if (visible) {
            close()
            return
        }
        const target = Array.from(Application.screens).find(item => item !== hostScreen)
        if (!target || Application.screens.length < 2)
            return
        screen = target
        x = target.virtualX
        y = target.virtualY
        showFullScreen()
    }

    Connections {
        target: Application
        function onScreensChanged() {
            if (Application.screens.length < 2)
                stage.close()
        }
    }
    Shortcut { sequence: "Escape"; enabled: stage.visible && stage.active; onActivated: stage.close() }
    Loader {
        anchors.fill: parent
        active: stage.visible
        sourceComponent: NowPlaying { stageWindow: stage }
    }
}
