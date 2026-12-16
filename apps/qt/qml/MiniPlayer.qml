import QtQuick

Window {
    id: mini
    readonly property alias controls: controls
    minimumWidth: controls.implicitWidth
    minimumHeight: controls.implicitHeight
    maximumWidth: minimumWidth
    maximumHeight: minimumHeight
    width: minimumWidth
    height: minimumHeight
    transientParent: null
    flags: Qt.Window | Qt.WindowStaysOnTopHint | (UiPrefs.values.miniFrameless ? Qt.FramelessWindowHint : 0)
    color: Theme.surfaceContainer
    title: Store.track ? Store.track.title + " · " + Store.track.artist : Application.displayName

    signal expand()
    Shortcut { sequence: "Escape"; enabled: mini.visible; onActivated: mini.expand() }
    onClosing: close => {
        close.accepted = false
        mini.expand()
    }
    function present(display) {
        if (display) screen = display
        x = screen.virtualX + screen.width - width - Theme.spacing.large
        y = screen.virtualY + Theme.spacing.large
        // LayerShellQt attaches to a single Wayland surface before it is mapped.
        // Keep the optional KDE import out of the application module on other desktops.
        if (Qt.platform.os === "linux" && Qt.platform.pluginName.startsWith("wayland")) {
            try {
                const helper = Qt.createQmlObject(`
                    import QtQml
                    import org.kde.layershell 1.0
                    QtObject {
                        function attach(host) {
                            host.Window.scope = "kopuz-mini"
                            host.Window.layer = Window.LayerOverlay
                            host.Window.anchors = Window.AnchorTop | Window.AnchorRight
                            host.Window.keyboardInteractivity = Window.KeyboardInteractivityOnDemand
                            host.Window.exclusionZone = 0
                        }
                    }`, mini, "MiniLayer")
                helper.attach(mini)
            } catch (error) {
                console.debug("Using floating mini player:", error.message)
            }
        }
        show()
    }

    MiniControls {
        id: controls
        anchors.fill: parent
        onExpand: mini.expand()
    }
}
