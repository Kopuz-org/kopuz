import QtQuick

Item {
    id: grip
    anchors.fill: parent
    TapHandler {
        onDoubleTapped: {
            const window = grip.Window.window
            if (window.visibility === Window.Maximized)
                window.showNormal()
            else
                window.showMaximized()
        }
    }
    DragHandler {
        target: null
        onActiveChanged: if (active) grip.Window.window.startSystemMove()
    }
}
