import QtQuick

Item {
    id: grip
    anchors.fill: parent
    function windowMenu(x, y) {
        const host = grip.Window.window
        Nav.menu([
            { label: qsTr("Minimize"), action: () => host.showMinimized() },
            { label: host.visibility === Window.Maximized ? qsTr("Restore") : qsTr("Maximize"),
                action: () => host.toggleMaximized() },
            { divider: true },
            { label: qsTr("Close"), action: () => host.close() }
        ], grip, x, y)
    }

    TapHandler {
        onDoubleTapped: point => {
            const host = grip.Window.window
            switch (Desktop.doubleClick) {
            case "none": break
            case "minimize": host.showMinimized(); break
            case "lower": host.lower(); break
            case "menu": grip.windowMenu(point.position.x, point.position.y); break
            default: host.toggleMaximized()
            }
        }
    }
    TapHandler {
        acceptedButtons: Qt.RightButton
        onTapped: point => grip.windowMenu(point.position.x, point.position.y)
    }
    DragHandler {
        target: null
        onActiveChanged: if (active) grip.Window.window.startSystemMove()
    }
}
