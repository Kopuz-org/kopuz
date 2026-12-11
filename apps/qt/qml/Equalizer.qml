import QtQuick

/// Three bars bouncing out of step, the sign that this song is the one playing.
Row {
    id: bars
    property color color: Theme.primary
    spacing: 2
    height: 14

    Repeater {
        model: 3
        Rectangle {
            required property int index
            width: 3
            radius: 1.5
            color: bars.color
            anchors.bottom: parent.bottom
            height: 4

            SequentialAnimation on height {
                loops: Animation.Infinite
                running: bars.visible
                NumberAnimation { to: 14; duration: 300 + index * 90; easing.type: Easing.InOutSine }
                NumberAnimation { to: 4 + index * 2; duration: 260 + index * 70; easing.type: Easing.InOutSine }
            }
        }
    }
}
