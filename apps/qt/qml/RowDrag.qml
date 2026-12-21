import QtQuick

DragHandler {
    id: drag
    required property string kind
    required property string label
    required property int position
    property var owner: null
    property var collect: null
    property bool canceled: false
    target: null
    acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
    acceptedButtons: Qt.LeftButton
    cursorShape: active ? Qt.ClosedHandCursor : Qt.ArrowCursor

    function updatePosition() {
        if (!tokenLoader.item || !tokenLoader.item.parent)
            return
        const at = parent.mapToItem(tokenLoader.item.parent, centroid.position.x, centroid.position.y)
        tokenLoader.item.x = at.x
        tokenLoader.item.y = at.y
    }

    onCanceled: {
        canceled = true
        if (tokenLoader.item)
            tokenLoader.item.Drag.cancel()
        tokenLoader.active = false
    }
    onActiveTranslationChanged: if (active) updatePosition()
    onActiveChanged: {
        if (active) {
            canceled = false
            tokenLoader.active = true
            updatePosition()
            if (tokenLoader.item)
                tokenLoader.item.Drag.active = true
        } else {
            if (!canceled && tokenLoader.item && tokenLoader.item.Drag.active)
                tokenLoader.item.Drag.drop()
            tokenLoader.active = false
        }
    }

    property Loader tokenLoader: Loader {
        active: false
        sourceComponent: Item {
            parent: drag.parent.Window.window?.contentItem || null
            z: 1000
            visible: drag.active
            Drag.source: drag
            Drag.keys: [drag.kind]
            Rectangle {
                x: Theme.spacing.normal
                y: Theme.spacing.normal
                width: title.width + Theme.spacing.large
                height: title.height + Theme.spacing.normal
                radius: Theme.rounding.small
                color: Theme.inverseSurface
                AppText {
                    id: title
                    anchors.centerIn: parent
                    text: drag.label
                    width: Math.min(implicitWidth, UiPrefs.tileWidth * 2)
                    elide: Text.ElideRight
                    color: Theme.inverseOnSurface
                }
            }
        }
    }
}
