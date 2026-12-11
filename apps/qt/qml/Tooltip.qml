import QtQuick

/// A plain Material tooltip above its parent, shown after the pointer rests a moment.
Item {
    id: tooltip
    property string text
    property bool shown: false

    anchors.horizontalCenter: parent.horizontalCenter
    anchors.bottom: parent.top
    anchors.bottomMargin: 6
    width: label.implicitWidth + 16
    height: 24
    z: 100
    visible: opacity > 0
    opacity: 0

    Timer {
        id: delay
        interval: 600
        running: tooltip.shown
        onTriggered: tooltip.opacity = 1
    }
    onShownChanged: if (!shown) opacity = 0

    Rectangle {
        anchors.fill: parent
        radius: 6
        color: Theme.inverseSurface
    }

    Text {
        id: label
        anchors.centerIn: parent
        text: tooltip.text
        color: Theme.inverseOnSurface
        font.pixelSize: Theme.font.smaller
    }

    Behavior on opacity {
        NumberAnimation {
            duration: Theme.anim.small
        }
    }
}
