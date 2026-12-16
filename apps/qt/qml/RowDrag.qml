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
        const at = parent.mapToItem(token.parent, centroid.position.x, centroid.position.y)
        token.x = at.x
        token.y = at.y
    }

    onCanceled: {
        canceled = true
        token.Drag.cancel()
    }
    onActiveTranslationChanged: if (active) updatePosition()
    onActiveChanged: {
        if (active) {
            canceled = false
            updatePosition()
            token.Drag.active = true
        } else if (!canceled && token.Drag.active) {
            token.Drag.drop()
        }
    }

    property Item token: Item {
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
