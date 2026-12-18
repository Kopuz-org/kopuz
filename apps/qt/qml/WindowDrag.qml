import QtQuick

Item {
    id: grip
    anchors.fill: parent
    function act(action, point) {
        const host = grip.Window.window
        switch (action) {
        case "toggle-maximize": host.toggleMaximized(); break
        case "minimize": host.showMinimized(); break
        case "lower": if (!host.wayland) host.lower(); break
        case "menu": host.windowMenu(grip, point.position.x, point.position.y); break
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
