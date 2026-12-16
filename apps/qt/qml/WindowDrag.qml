import QtQuick

Item {
    id: grip
    anchors.fill: parent
    function windowMenu(x, y) {
        const host = grip.Window.window
        if (Desktop.hints.waylandFrame) {
            host.windowMenuRequested()
            return
        }
        Nav.menu([
            { label: Api.t("minimize"), action: () => host.showMinimized() },
            { label: host.visibility === Window.Maximized ? Api.t("restore_window") : Api.t("maximize"),
                action: () => host.toggleMaximized() },
            { divider: true },
            { label: Api.t("close"), action: () => host.close() }
        ], grip, x, y)
    }

    function act(action, point) {
        const host = grip.Window.window
        switch (action) {
        case "toggle-maximize": host.toggleMaximized(); break
        case "minimize": host.showMinimized(); break
        case "lower": if (!host.wayland) host.lower(); break
        case "menu": grip.windowMenu(point.position.x, point.position.y); break
        }
    }
    TapHandler {
        onDoubleTapped: point => grip.act(Desktop.doubleClick, point)
    }
    TapHandler {
        acceptedButtons: Qt.RightButton | Qt.MiddleButton
        onPressedChanged: if (pressed)
            grip.act(point.pressedButtons & Qt.MiddleButton ? Desktop.middleClick : Desktop.rightClick, point)
    }
    DragHandler {
        target: null
        onActiveChanged: if (active) grip.Window.window.startSystemMove()
    }
}
